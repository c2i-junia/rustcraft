//! The moderation of the official network: the accounts muted, for a time or until unmuted,
//! whose chat its servers refuse (they read them in their realm config, every minute), the
//! warnings given to players, and the reports its players send with `/report`, with the last
//! lines of the server's chat, which the servers pass on with their realm token and the admins
//! and moderators read on the web admin's Players page.

use rustcraft_protocol::api::{
    chat_extract, ErrorCode, PlayerWarning, ReportChatLine, ReportRequest, REPORT_REASON_LENGTH,
};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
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
/// The longest reason of a warning, in `char`s.
pub const WARNING_REASON_LENGTH: usize = 200;
/// The lengths a mute may have, in hours: an hour, a day, a week. None is until unmuted.
pub const MUTE_HOURS: [i32; 3] = [1, 24, 24 * 7];

/// The condition of a mute `m` that holds now: with no end, or one to come.
const MUTE_HOLDS: &str = "(m.expires_at IS NULL OR m.expires_at > now())";

/// The accounts muted on the network now, for the config of its realms: a mute past its end is
/// left out, so that the servers, which read it every minute, let the account chat again.
pub async fn muted(db: &PgPool) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(&format!(
        "SELECT m.account_id FROM network_mutes m WHERE {MUTE_HOLDS} ORDER BY m.account_id"
    ))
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
/// The chat it carries is kept as [`chat_extract`] cuts it.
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
    let chat = request
        .chat
        .clone()
        .map(chat_extract)
        .map(|lines| serde_json::to_value(lines).unwrap_or_default());
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO network_reports (reporter_id, reported_id, realm_id, reason, chat) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(request.reporter)
    .bind(request.reported)
    .bind(realm)
    .bind(&reason)
    .bind(chat)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

#[derive(Clone, Debug, Serialize)]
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
    /// Whether the server joined the last lines of its chat ([`report_chat`]).
    pub has_chat: bool,
}

/// Which reports [`reports_where`] lists.
#[derive(Clone, Copy, Debug)]
pub enum Reports {
    /// The open ones, or all when `true`.
    Open(bool),
    /// Those about the account, open or not.
    About(Uuid),
    /// Those the account sent, open or not.
    By(Uuid),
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
    bool,
);

/// The reports, newest first: the open ones only unless `all`, `limit` at most.
pub async fn reports(db: &PgPool, all: bool, limit: i64) -> Result<Vec<ReportItem>, sqlx::Error> {
    reports_where(db, Reports::Open(all), limit).await
}

/// The reports `which` names, newest first, `limit` at most.
pub async fn reports_where(
    db: &PgPool,
    which: Reports,
    limit: i64,
) -> Result<Vec<ReportItem>, sqlx::Error> {
    let (all, about, by) = match which {
        Reports::Open(all) => (all, None, None),
        Reports::About(account) => (true, Some(account), None),
        Reports::By(account) => (true, None, Some(account)),
    };
    let rows: Vec<ReportRow> = sqlx::query_as(&format!(
        "SELECT n.id, n.reporter_id, a.username::text, n.reported_id, b.username::text, \
             EXISTS (SELECT 1 FROM network_mutes m \
                 WHERE m.account_id = n.reported_id AND {MUTE_HOLDS}), \
             n.realm_id, COALESCE(r.game, r.kind), n.reason, n.created_at, n.resolved_at, \
             n.resolved_by, n.chat IS NOT NULL \
         FROM network_reports n \
         JOIN accounts a ON a.id = n.reporter_id \
         JOIN accounts b ON b.id = n.reported_id \
         LEFT JOIN realms r ON r.id = n.realm_id \
         WHERE ($1 OR n.resolved_at IS NULL) \
             AND ($2::uuid IS NULL OR n.reported_id = $2) \
             AND ($3::uuid IS NULL OR n.reporter_id = $3) \
         ORDER BY n.id DESC LIMIT $4"
    ))
    .bind(all)
    .bind(about)
    .bind(by)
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
                has_chat,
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
                has_chat,
            },
        )
        .collect())
}

/// The lines of chat joined to the report `id`, oldest first: none when it has no such report,
/// empty when its server joined none.
pub async fn report_chat(db: &PgPool, id: i64) -> Result<Option<Vec<ReportChatLine>>, sqlx::Error> {
    let chat: Option<Option<serde_json::Value>> =
        sqlx::query_scalar("SELECT chat FROM network_reports WHERE id = $1")
            .bind(id)
            .fetch_optional(db)
            .await?;
    Ok(chat.map(|chat| {
        chat.and_then(|chat| serde_json::from_value(chat).ok())
            .unwrap_or_default()
    }))
}

/// Marks every open report about `account` as dealt with, in `tx`, and writes
/// `network_reports_resolved` with their ids when there were some. Returns how many.
pub async fn resolve_about(
    tx: &mut PgConnection,
    actor: &Actor,
    account: Uuid,
) -> Result<usize, sqlx::Error> {
    let ids: Vec<i64> = sqlx::query_scalar(
        "UPDATE network_reports SET resolved_at = now(), resolved_by = $2 \
         WHERE reported_id = $1 AND resolved_at IS NULL RETURNING id",
    )
    .bind(account)
    .bind(actor.name())
    .fetch_all(&mut *tx)
    .await?;
    if !ids.is_empty() {
        actor
            .record(
                tx,
                "network_reports_resolved",
                Some(account),
                json!({"report_ids": ids}),
            )
            .await?;
    }
    Ok(ids.len())
}

/// Marks every open report about `account` as dealt with (Dismiss on the Players page).
pub async fn resolve_all(db: &PgPool, actor: &Actor, account: Uuid) -> Result<usize, AdminError> {
    let mut tx = db.begin().await?;
    let count = resolve_about(&mut tx, actor, account).await?;
    if count == 0 {
        return Err(AdminError::NotFound(
            "No open report is about that account.".to_owned(),
        ));
    }
    tx.commit().await?;
    Ok(count)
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
#[derive(Clone, Debug, Serialize)]
pub struct MuteItem {
    pub account: AccountRef,
    pub reason: Option<String>,
    pub muted_by: String,
    pub created_at: i64,
    /// When it ends; none until unmuted.
    pub expires_at: Option<i64>,
}

type MuteRow = (
    Uuid,
    String,
    Option<String>,
    String,
    OffsetDateTime,
    Option<OffsetDateTime>,
);

/// The accounts muted now, `account` only when given, the latest first.
pub async fn mutes_of(db: &PgPool, account: Option<Uuid>) -> Result<Vec<MuteItem>, sqlx::Error> {
    let rows: Vec<MuteRow> = sqlx::query_as(&format!(
        "SELECT m.account_id, a.username::text, m.reason, m.muted_by, m.created_at, \
             m.expires_at \
         FROM network_mutes m JOIN accounts a ON a.id = m.account_id \
         WHERE {MUTE_HOLDS} AND ($1::uuid IS NULL OR m.account_id = $1) \
         ORDER BY m.created_at DESC, a.username"
    ))
    .bind(account)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, username, reason, muted_by, created_at, expires_at)| MuteItem {
                account: AccountRef { id, username },
                reason,
                muted_by,
                created_at: created_at.unix_timestamp(),
                expires_at: expires_at.map(OffsetDateTime::unix_timestamp),
            },
        )
        .collect())
}

/// The accounts muted now, the latest first.
pub async fn mutes(db: &PgPool) -> Result<Vec<MuteItem>, sqlx::Error> {
    mutes_of(db, None).await
}

/// An optional reason, trimmed: none when empty, refused beyond `max` characters.
fn optional_reason(reason: Option<&str>, max: usize) -> Result<Option<String>, AdminError> {
    match reason.map(str::trim).filter(|reason| !reason.is_empty()) {
        Some(reason) => Ok(Some(clean_reason(reason, max).ok_or_else(|| {
            AdminError::Invalid(format!(
                "The reason has at most {max} characters, none of them a control character."
            ))
        })?)),
        None => Ok(None),
    }
}

/// A sanction of [`mute`] or [`warn`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Sanction<'a> {
    pub reason: Option<&'a str>,
    /// How long a mute lasts, one of [`MUTE_HOURS`]; none until unmuted.
    pub hours: Option<i32>,
    /// Also marks the open reports about the account as dealt with.
    pub resolve: bool,
}

/// Mutes `account` on the network, with an optional reason, for one of [`MUTE_HOURS`] or until
/// unmuted: its servers refuse its chat within a minute, and let it chat again within a minute
/// of its end. A mute past its end is replaced. Writes `network_muted`.
pub async fn mute(
    db: &PgPool,
    actor: &Actor,
    account: Uuid,
    sanction: Sanction<'_>,
) -> Result<(), AdminError> {
    let reason = sanction.reason;
    if sanction
        .hours
        .is_some_and(|hours| !MUTE_HOURS.contains(&hours))
    {
        return Err(AdminError::Invalid(
            "A mute lasts 1 hour, 24 hours, 7 days, or until unmuted.".to_owned(),
        ));
    }
    let reason = optional_reason(reason, MUTE_REASON_LENGTH)?;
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
    // a mute past its end gives way to the new one
    let inserted = sqlx::query(
        "INSERT INTO network_mutes (account_id, reason, muted_by, expires_at) \
         VALUES ($1, $2, $3, now() + make_interval(hours => $4)) \
         ON CONFLICT (account_id) DO UPDATE SET reason = EXCLUDED.reason, \
             muted_by = EXCLUDED.muted_by, created_at = now(), \
             expires_at = EXCLUDED.expires_at \
         WHERE network_mutes.expires_at IS NOT NULL AND network_mutes.expires_at <= now()",
    )
    .bind(account)
    .bind(&reason)
    .bind(actor.name())
    .bind(sanction.hours)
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
            json!({"reason": reason, "hours": sanction.hours}),
        )
        .await?;
    if sanction.resolve {
        resolve_about(&mut tx, actor, account).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Lets `account` chat on the network again. Writes `network_unmuted`.
pub async fn unmute(db: &PgPool, actor: &Actor, account: Uuid) -> Result<(), AdminError> {
    let mut tx = db.begin().await?;
    let removed = sqlx::query(&format!(
        "DELETE FROM network_mutes m WHERE m.account_id = $1 AND {MUTE_HOLDS}"
    ))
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

/// A warning given to a player.
#[derive(Debug, Serialize)]
pub struct WarningItem {
    pub id: i64,
    pub reason: String,
    pub warned_by: String,
    pub created_at: i64,
    /// When a server of the network showed it to the player; none until then.
    pub delivered_at: Option<i64>,
}

/// Warns `account`, which must not be deleted, with a reason of 1 to [`WARNING_REASON_LENGTH`]
/// characters. The warning is kept, for its file; a server of the network shows it to the player
/// later, and marks it delivered. Writes `network_warned`, and returns its id.
pub async fn warn(
    db: &PgPool,
    actor: &Actor,
    account: Uuid,
    sanction: Sanction<'_>,
) -> Result<i64, AdminError> {
    let reason = optional_reason(sanction.reason, WARNING_REASON_LENGTH)?
        .ok_or_else(|| AdminError::Invalid("Give a reason.".to_owned()))?;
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
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO network_warnings (account_id, reason, warned_by) VALUES ($1, $2, $3) \
         RETURNING id",
    )
    .bind(account)
    .bind(&reason)
    .bind(actor.name())
    .fetch_one(&mut *tx)
    .await?;
    actor
        .record(
            &mut tx,
            "network_warned",
            Some(account),
            json!({"reason": reason, "warning_id": id}),
        )
        .await?;
    if sanction.resolve {
        resolve_about(&mut tx, actor, account).await?;
    }
    tx.commit().await?;
    Ok(id)
}

/// Withdraws the warning `id`, which no server showed yet: the player never sees it. Writes
/// `network_warning_withdrawn` on its account, in the transaction of the delete. The account it
/// was about, or `NotFound` when it was shown already, withdrawn, or never was.
pub async fn withdraw_warning(db: &PgPool, actor: &Actor, id: i64) -> Result<Uuid, AdminError> {
    let mut tx = db.begin().await?;
    let removed: Option<(Uuid, String)> = sqlx::query_as(
        "DELETE FROM network_warnings WHERE id = $1 AND delivered_at IS NULL \
         RETURNING account_id, reason",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((account, reason)) = removed else {
        return Err(AdminError::NotFound(
            "No warning waits with that id: it was shown already, or withdrawn.".to_owned(),
        ));
    };
    actor
        .record(
            &mut tx,
            "network_warning_withdrawn",
            Some(account),
            json!({"warning_id": id, "reason": reason}),
        )
        .await?;
    tx.commit().await?;
    Ok(account)
}

/// The account a warning no server showed yet is about.
pub async fn waiting_warning_account(db: &PgPool, id: i64) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT account_id FROM network_warnings WHERE id = $1 AND delivered_at IS NULL",
    )
    .bind(id)
    .fetch_optional(db)
    .await
}

/// The warnings of `account`, the latest first.
pub async fn warnings(db: &PgPool, account: Uuid) -> Result<Vec<WarningItem>, sqlx::Error> {
    let rows: Vec<(i64, String, String, OffsetDateTime, Option<OffsetDateTime>)> = sqlx::query_as(
        "SELECT id, reason, warned_by, created_at, delivered_at FROM network_warnings \
             WHERE account_id = $1 ORDER BY id DESC",
    )
    .bind(account)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, reason, warned_by, created_at, delivered_at)| WarningItem {
                id,
                reason,
                warned_by,
                created_at: created_at.unix_timestamp(),
                delivered_at: delivered_at.map(OffsetDateTime::unix_timestamp),
            },
        )
        .collect())
}

/// The most warnings a realm's config carries.
pub const UNDELIVERED_PER_CONFIG: i64 = 50;
/// The most warnings a server marks delivered at once.
pub const MAX_DELIVERED: usize = 100;

/// The warnings no server showed yet of the accounts connected to the realm `realm` (as its
/// presence tells), the oldest first, for its config: the server shows each to its player, then
/// marks it delivered ([`delivered`]).
pub async fn undelivered(db: &PgPool, realm: Uuid) -> Result<Vec<PlayerWarning>, sqlx::Error> {
    let rows: Vec<(i64, Uuid, String)> = sqlx::query_as(
        "SELECT w.id, w.account_id, w.reason FROM network_warnings w \
         JOIN network_presence p ON p.account_id = w.account_id AND p.realm_id = $1 \
         WHERE w.delivered_at IS NULL ORDER BY w.id LIMIT $2",
    )
    .bind(realm)
    .bind(UNDELIVERED_PER_CONFIG)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, account, reason)| PlayerWarning {
            id,
            account,
            reason,
        })
        .collect())
}

/// Marks the warnings `ids` delivered, those not marked yet: a server of the network showed them
/// to their players. How many it marked.
pub async fn delivered(db: &PgPool, ids: &[i64]) -> Result<u64, AppError> {
    if ids.len() > MAX_DELIVERED {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            format!("{MAX_DELIVERED} warnings at most at once."),
        ));
    }
    Ok(sqlx::query(
        "UPDATE network_warnings SET delivered_at = now() \
         WHERE id = ANY($1) AND delivered_at IS NULL",
    )
    .bind(ids.to_vec())
    .execute(db)
    .await?
    .rows_affected())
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
