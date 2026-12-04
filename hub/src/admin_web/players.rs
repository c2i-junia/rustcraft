//! The Players page of the web admin: its summary (`GET /v1/admin/players/summary`), the inbox
//! of reports, the file of a player, and the sanctions (warn, mute for a time, suspend, dismiss
//! the reports), which an admin or a moderator gives ([`StaffSession`]). A moderator does not
//! sanction an admin or another moderator, and nobody sanctions themselves; nor do they see
//! anything of friend invites.

use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post},
    Json, Router,
};
use rustcraft_protocol::{
    api::{ErrorCode, ReportChatLine},
    cosmetics::Looks,
    progression::level_of,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{account_id, staff_actor, unix, AuditRow, AUDIT_ROW, NOT_INVITES};
use crate::{
    error::AppError,
    live::Topic,
    network::{
        moderation::{self, AccountRef, MuteItem, ReportItem, Reports, Sanction, WarningItem},
        progression, workshop,
    },
    presence::{self, ModeTotals, Present},
    routes::ApiJson,
    sessions::StaffSession,
    AppState,
};

/// The most open reports the inbox reads.
const INBOX_REPORTS: i64 = 500;
/// The reports received, and those sent, a file lists.
const FILE_REPORTS: i64 = 50;
/// The events of the timeline of a file.
const TIMELINE: usize = 100;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/moderation/inbox", get(inbox))
        .route("/moderation/reports/{id}/chat", get(report_chat))
        .route("/moderation/players/{account}/warn", post(warn))
        .route("/moderation/players/{account}/resolve", post(resolve))
        .route("/moderation/overview", get(overview))
        .route("/moderation/warnings/{id}", delete(withdraw_warning))
        .route("/accounts/{id}/file", get(file))
        .route("/players/summary", get(summary))
}

/// Refuses when a moderator acts on an admin or another moderator: only an admin does.
pub(super) async fn moderator_may_sanction(
    db: &PgPool,
    session: &StaffSession,
    account: Uuid,
) -> Result<(), AppError> {
    if session.admin {
        return Ok(());
    }
    let staff: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM account_roles \
         WHERE account_id = $1 AND role IN ('admin', 'moderator'))",
    )
    .bind(account)
    .fetch_one(db)
    .await?;
    if staff {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "A moderator cannot sanction an admin or a moderator.",
        ));
    }
    Ok(())
}

/// [`moderator_may_sanction`], and nobody sanctions themselves.
pub(super) async fn may_sanction(
    db: &PgPool,
    session: &StaffSession,
    account: Uuid,
) -> Result<(), AppError> {
    if session.account_id == account {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "You cannot sanction yourself.",
        ));
    }
    moderator_may_sanction(db, session, account).await
}

/// What a sanction changes: the inbox, the file, and the Pulse's count of reports.
pub(super) fn notify_sanction(state: &AppState) {
    state.notify(Topic::Reports);
    state.notify(Topic::Accounts);
    state.notify(Topic::Pulse);
}

/// How much a case of the inbox weighs: `high` from 3 players reporting or 5 reports in a week,
/// `medium` from 2 or 2, else `low`.
fn severity(reporters: usize, week: i64) -> &'static str {
    if reporters >= 3 || week >= 5 {
        "high"
    } else if reporters >= 2 || week >= 2 {
        "medium"
    } else {
        "low"
    }
}

/// The open reports about one player.
#[derive(Debug, Serialize)]
struct Case {
    reported: AccountRef,
    /// `active`, `suspended` or `deleted`.
    status: String,
    /// `high`, `medium` or `low`.
    severity: &'static str,
    /// The players who reported it, each once.
    reporters: usize,
    /// All its reports of the last 7 days, open or not.
    week: i64,
    latest_at: i64,
    /// Its mute now, if any.
    mute: Option<MuteItem>,
    /// Its open reports, newest first.
    reports: Vec<ReportItem>,
    /// What it already got, for the case's "What they already got".
    history: CaseHistory,
    /// Where it plays on the network now: `lobby` or a game's id; none when it is not on it.
    online: Option<String>,
}

/// What a reported player already got.
#[derive(Debug, Default, Serialize)]
struct CaseHistory {
    /// When its account was made.
    created_at: i64,
    /// Its warnings, the latest first, 5 at most, and how many in all.
    warnings: Vec<WarningItem>,
    warnings_total: i64,
    /// The mutes and the suspensions it was given, ever (from the log).
    mutes: i64,
    suspensions: i64,
}

#[derive(Debug, Serialize)]
struct Inbox {
    /// The gravest first, then the most recent.
    cases: Vec<Case>,
    /// The accounts muted now, the latest first.
    mutes: Vec<MuteItem>,
}

/// `GET /v1/admin/moderation/inbox`: the open reports by player reported, and the mutes.
async fn inbox(
    State(state): State<AppState>,
    _session: StaffSession,
) -> Result<Json<Inbox>, AppError> {
    let db = &state.db;
    let open = moderation::reports_where(db, Reports::Open(false), INBOX_REPORTS).await?;
    let mutes = moderation::mutes(db).await?;
    let mut by_account: HashMap<Uuid, Vec<ReportItem>> = HashMap::new();
    for report in open {
        by_account
            .entry(report.reported.id)
            .or_default()
            .push(report);
    }
    let ids: Vec<Uuid> = by_account.keys().copied().collect();
    let facts: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT a.id, a.status, (SELECT count(*) FROM network_reports n \
             WHERE n.reported_id = a.id AND n.created_at > now() - interval '7 days') \
         FROM accounts a WHERE a.id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let facts: HashMap<Uuid, (String, i64)> = facts
        .into_iter()
        .map(|(id, status, week)| (id, (status, week)))
        .collect();
    let mut cases: Vec<Case> = by_account
        .into_iter()
        .map(|(id, reports)| {
            let mut reporters: Vec<Uuid> = reports.iter().map(|r| r.reporter.id).collect();
            reporters.sort_unstable();
            reporters.dedup();
            let (status, week) = facts.get(&id).cloned().unwrap_or_default();
            let first = &reports[0];
            Case {
                reported: first.reported.clone(),
                status,
                severity: severity(reporters.len(), week),
                reporters: reporters.len(),
                week,
                latest_at: first.created_at,
                mute: None,
                reports,
                history: CaseHistory::default(),
                online: None,
            }
        })
        .collect();
    let histories: Vec<(Uuid, time::OffsetDateTime, i64, i64, i64)> = sqlx::query_as(
        "SELECT a.id, a.created_at, \
             (SELECT count(*) FROM network_warnings w WHERE w.account_id = a.id), \
             (SELECT count(*) FROM audit_log l WHERE l.account_id = a.id \
                 AND l.action = 'network_muted'), \
             (SELECT count(*) FROM audit_log l WHERE l.account_id = a.id \
                 AND l.action = 'suspended') \
         FROM accounts a WHERE a.id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let online: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT p.account_id, r.kind, r.game FROM network_presence p \
         JOIN realms r ON r.id = p.realm_id AND r.state IN ('starting', 'running') \
         WHERE p.account_id = ANY($1) AND p.seen_at > now() - $2 * interval '1 second'",
    )
    .bind(&ids)
    .bind(crate::network::parties::ONLINE_SECS)
    .fetch_all(db)
    .await?;
    for case in &mut cases {
        let id = case.reported.id;
        case.mute = mutes.iter().find(|mute| mute.account.id == id).cloned();
        if let Some((_, created, warnings_total, muted, suspended)) =
            histories.iter().find(|row| row.0 == id)
        {
            let mut warnings = moderation::warnings(db, id).await?;
            warnings.truncate(5);
            case.history = CaseHistory {
                created_at: created.unix_timestamp(),
                warnings,
                warnings_total: *warnings_total,
                mutes: *muted,
                suspensions: *suspended,
            };
        }
        case.online = online
            .iter()
            .find(|row| row.0 == id)
            .map(|(_, kind, game)| match kind.as_str() {
                "lobby" => "lobby".to_owned(),
                _ => game.clone().unwrap_or_else(|| "game".to_owned()),
            });
    }
    let rank = |case: &Case| match case.severity {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    };
    cases.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then(b.latest_at.cmp(&a.latest_at))
            .then(a.reported.username.cmp(&b.reported.username))
    });
    Ok(Json(Inbox { cases, mutes }))
}

#[derive(Debug, Serialize)]
struct ChatPage {
    /// Oldest first; empty when its server joined none.
    chat: Vec<ReportChatLine>,
}

/// `GET /v1/admin/moderation/reports/{id}/chat`: the lines of chat joined to a report.
async fn report_chat(
    State(state): State<AppState>,
    _session: StaffSession,
    Path(id): Path<String>,
) -> Result<Json<ChatPage>, AppError> {
    let missing = || AppError::new(ErrorCode::NotFound, "No report has that id.");
    let id: i64 = id.parse().map_err(|_| missing())?;
    let chat = moderation::report_chat(&state.db, id)
        .await?
        .ok_or_else(missing)?;
    Ok(Json(ChatPage { chat }))
}

/// `POST /v1/admin/moderation/players/{account}/warn`
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WarnRequest {
    reason: String,
    /// Also marks the open reports about the account as dealt with.
    #[serde(default)]
    resolve: bool,
}

#[derive(Debug, Serialize)]
struct Warned {
    id: i64,
}

async fn warn(
    State(state): State<AppState>,
    session: StaffSession,
    Path(account): Path<String>,
    ApiJson(request): ApiJson<WarnRequest>,
) -> Result<(StatusCode, Json<Warned>), AppError> {
    let account = account_id(&account)?;
    may_sanction(&state.db, &session, account).await?;
    let sanction = Sanction {
        reason: Some(&request.reason),
        hours: None,
        resolve: request.resolve,
    };
    let id = moderation::warn(&state.db, &staff_actor(&session), account, sanction).await?;
    notify_sanction(&state);
    Ok((StatusCode::CREATED, Json(Warned { id })))
}

#[derive(Debug, Serialize)]
struct Resolved {
    resolved: usize,
}

/// `POST /v1/admin/moderation/players/{account}/resolve`: dismisses every open report about it.
async fn resolve(
    State(state): State<AppState>,
    session: StaffSession,
    Path(account): Path<String>,
) -> Result<Json<Resolved>, AppError> {
    let account = account_id(&account)?;
    let resolved = moderation::resolve_all(&state.db, &staff_actor(&session), account).await?;
    state.notify(Topic::Reports);
    state.notify(Topic::Pulse);
    Ok(Json(Resolved { resolved }))
}

/// A warning no server showed yet, as "In force now" lists it.
#[derive(Debug, Serialize)]
struct WaitingWarning {
    id: i64,
    account: AccountRef,
    reason: String,
    warned_by: String,
    created_at: i64,
}

/// An account suspended now.
#[derive(Debug, Serialize)]
struct SuspendedItem {
    account: AccountRef,
    reason: Option<String>,
    /// Who suspended it and when, from the log; none for a suspension older than it.
    suspended_by: Option<String>,
    since: Option<i64>,
}

/// A moderation action of the log.
#[derive(Debug, Serialize)]
struct ClosedItem {
    at: i64,
    actor: String,
    action: String,
    account: Option<AccountRef>,
    details: Value,
}

/// An account suspended: id, name, reason, who and when, from the log.
type SuspendedRow = (
    Uuid,
    String,
    Option<String>,
    Option<String>,
    Option<time::OffsetDateTime>,
);
/// A row of the log: when, who, what, on which account and its name, its details.
type ClosedRow = (
    time::OffsetDateTime,
    String,
    String,
    Option<Uuid>,
    Option<String>,
    Value,
);

/// `GET /v1/admin/moderation/overview`: the tiles and the right column of the Moderation page.
#[derive(Debug, Serialize)]
struct ModerationOverview {
    /// The players with open reports, and those reports.
    open_cases: i64,
    open_reports: i64,
    mutes: Vec<MuteItem>,
    /// The warnings no server showed yet, the oldest first.
    warnings: Vec<WaitingWarning>,
    suspended: Vec<SuspendedItem>,
    /// The moderation actions of the last 7 days, the latest first, 50 at most.
    closed: Vec<ClosedItem>,
}

/// The actions of the log the Moderation page tells as closed.
pub(super) const MODERATION_ACTIONS: [&str; 9] = [
    "network_warned",
    "network_muted",
    "network_unmuted",
    "network_reports_resolved",
    "network_report_resolved",
    "network_warning_withdrawn",
    "network_record_removed",
    "suspended",
    "unsuspended",
];

async fn overview(
    State(state): State<AppState>,
    _session: StaffSession,
) -> Result<Json<ModerationOverview>, AppError> {
    let db = &state.db;
    let (open_cases, open_reports): (i64, i64) = sqlx::query_as(
        "SELECT count(DISTINCT reported_id), count(*) FROM network_reports \
         WHERE resolved_at IS NULL",
    )
    .fetch_one(db)
    .await?;
    let warnings: Vec<(i64, Uuid, String, String, String, time::OffsetDateTime)> = sqlx::query_as(
        "SELECT w.id, a.id, a.username::text, w.reason, w.warned_by, w.created_at \
         FROM network_warnings w JOIN accounts a ON a.id = w.account_id \
         WHERE w.delivered_at IS NULL AND a.status <> 'deleted' ORDER BY w.id",
    )
    .fetch_all(db)
    .await?;
    let suspended: Vec<SuspendedRow> = sqlx::query_as(
        "SELECT a.id, a.username::text, a.status_reason, l.actor, l.at FROM accounts a \
             LEFT JOIN LATERAL (SELECT actor, at FROM audit_log \
                 WHERE account_id = a.id AND action = 'suspended' \
                 ORDER BY id DESC LIMIT 1) l ON true \
             WHERE a.status = 'suspended' ORDER BY l.at DESC NULLS LAST, a.username",
    )
    .fetch_all(db)
    .await?;
    let closed: Vec<ClosedRow> = sqlx::query_as(
        "SELECT l.at, l.actor, l.action, l.account_id, a.username::text, l.details \
             FROM audit_log l LEFT JOIN accounts a ON a.id = l.account_id \
             WHERE l.action = ANY($1) AND l.at > now() - interval '7 days' \
             ORDER BY l.id DESC LIMIT 50",
    )
    .bind(&MODERATION_ACTIONS[..])
    .fetch_all(db)
    .await?;
    Ok(Json(ModerationOverview {
        open_cases,
        open_reports,
        mutes: moderation::mutes(db).await?,
        warnings: warnings
            .into_iter()
            .map(
                |(id, account, username, reason, warned_by, at)| WaitingWarning {
                    id,
                    account: AccountRef {
                        id: account,
                        username,
                    },
                    reason,
                    warned_by,
                    created_at: at.unix_timestamp(),
                },
            )
            .collect(),
        suspended: suspended
            .into_iter()
            .map(|(id, username, reason, by, at)| SuspendedItem {
                account: AccountRef { id, username },
                reason,
                suspended_by: by,
                since: at.map(time::OffsetDateTime::unix_timestamp),
            })
            .collect(),
        closed: closed
            .into_iter()
            .map(
                |(at, actor, action, account, username, details)| ClosedItem {
                    at: at.unix_timestamp(),
                    actor,
                    action,
                    account: account
                        .zip(username)
                        .map(|(id, username)| AccountRef { id, username }),
                    details,
                },
            )
            .collect(),
    }))
}

/// `DELETE /v1/admin/moderation/warnings/{id}`: withdraws a warning no server showed yet.
async fn withdraw_warning(
    State(state): State<AppState>,
    session: StaffSession,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let missing = || {
        AppError::new(
            ErrorCode::NotFound,
            "No warning waits with that id: it was shown already, or withdrawn.",
        )
    };
    let id: i64 = id.parse().map_err(|_| missing())?;
    let account = moderation::waiting_warning_account(&state.db, id)
        .await?
        .ok_or_else(missing)?;
    moderator_may_sanction(&state.db, &session, account).await?;
    moderation::withdraw_warning(&state.db, &staff_actor(&session), id).await?;
    notify_sanction(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// A member of a group of the network.
#[derive(Debug, Serialize)]
struct PartyMember {
    id: Uuid,
    username: String,
    leader: bool,
}

/// What a player has on the official network.
#[derive(Debug, Serialize)]
struct Profile {
    /// Its Braise level, from its experience.
    level: u32,
    xp: u64,
    /// The coins, which the Workshop calls shards.
    coins: u64,
    played: u32,
    wins: u32,
    nights_played: u32,
    nights_won: u32,
    /// The ids of the trophies it unlocked.
    trophies: Vec<String>,
    /// The ids of the cosmetics it owns, bought or earned.
    cosmetics: Vec<String>,
    /// What it wears.
    looks: Looks,
    /// Its group now, the leader first; empty when it is in none.
    party: Vec<PartyMember>,
}

/// The days of the time by mode of a file.
const TIME_DAYS: u32 = 7;
/// How recently a game must have been used to count on the tile of old versions.
const GAME_SEEN_DAYS: i64 = 30;

/// Where a player played over the last [`TIME_DAYS`], in seconds, by mode, never with whom.
/// The invites are none for a moderator.
#[derive(Debug, Serialize)]
struct TimeSpent {
    days: u32,
    official: i64,
    realm: i64,
    invite_host: Option<i64>,
    invite_guest: Option<i64>,
}

/// A hosted world the player is a member of (not its owner).
#[derive(Debug, Serialize)]
struct Membership {
    id: Uuid,
    name: String,
    owner: String,
    /// `member` or `operator`.
    role: String,
    state: String,
}

/// What the file says of how the account reaches the hub.
#[derive(Debug, Serialize)]
struct Access {
    /// The failed logins of the last 24 hours on this account.
    failed_logins_24h: i64,
    /// When its last certificate neither revoked nor expired expires (Unix seconds).
    certificate_expires_at: Option<i64>,
}

/// One thing in the history of a player, the newest first: a row of the audit log on its account
/// (`kind` `audit`, the sanctions among them), or a report it received (`report_received`) or
/// sent (`report_sent`).
#[derive(Debug, Serialize)]
struct TimelineItem {
    at: i64,
    kind: &'static str,
    /// The actor of an audit row; the other player of a report.
    actor: String,
    /// The action of an audit row; none for a report.
    action: Option<String>,
    details: Value,
}

/// `GET /v1/admin/accounts/{id}/file`: what the Players page shows of a player besides its
/// account ([`super::account`]).
#[derive(Debug, Serialize)]
struct PlayerFile {
    profile: Profile,
    /// Its mute now, if any.
    mute: Option<MuteItem>,
    warnings: Vec<WarningItem>,
    /// The latest 50 of each, newest first.
    reports_received: Vec<ReportItem>,
    reports_sent: Vec<ReportItem>,
    timeline: Vec<TimelineItem>,
    /// Where it is now, as the presence shows it to the session; none when offline.
    now: Option<Present>,
    time: TimeSpent,
    /// The hosted worlds it is a member of.
    member_of: Vec<Membership>,
    access: Access,
}

async fn profile(db: &PgPool, account: Uuid) -> Result<Profile, AppError> {
    let totals: Option<(i64, i32, i32, i64, i32, i32)> = sqlx::query_as(
        "SELECT coins, played, wins, xp, nights_played, nights_won FROM network_profiles \
         WHERE account_id = $1",
    )
    .bind(account)
    .fetch_optional(db)
    .await?;
    let (coins, played, wins, xp, nights_played, nights_won) = totals.unwrap_or_default();
    let xp = u64::try_from(xp).unwrap_or(0);
    let count = |n: i32| u32::try_from(n).unwrap_or(0);
    let mut conn = db.acquire().await?;
    let mut trophies: Vec<String> = progression::unlocked(&mut conn, account)
        .await?
        .into_iter()
        .collect();
    trophies.sort();
    let cosmetics = workshop::owned_by(&mut conn, account, xp).await?;
    let looks = workshop::looks(&mut conn, &[account])
        .await?
        .remove(&account)
        .unwrap_or_default();
    let party: Vec<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT a.id, a.username::text, m.leader FROM network_party_members m \
         JOIN accounts a ON a.id = m.account_id \
         WHERE m.party_id = (SELECT party_id FROM network_party_members WHERE account_id = $1) \
         ORDER BY m.leader DESC, m.joined_at, a.username",
    )
    .bind(account)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Profile {
        level: level_of(xp),
        xp,
        coins: u64::try_from(coins).unwrap_or(0),
        played: count(played),
        wins: count(wins),
        nights_played: count(nights_played),
        nights_won: count(nights_won),
        trophies,
        cosmetics,
        looks,
        party: party
            .into_iter()
            .map(|(id, username, leader)| PartyMember {
                id,
                username,
                leader,
            })
            .collect(),
    })
}

fn report_event(report: &ReportItem, received: bool) -> TimelineItem {
    let other = if received {
        &report.reporter
    } else {
        &report.reported
    };
    TimelineItem {
        at: report.created_at,
        kind: if received {
            "report_received"
        } else {
            "report_sent"
        },
        actor: other.username.clone(),
        action: None,
        details: json!({
            "report_id": report.id,
            "account_id": other.id,
            "reason": report.reason,
            "place": report.place,
            "resolved": report.resolved_at.is_some(),
        }),
    }
}

async fn file(
    State(state): State<AppState>,
    session: StaffSession,
    Path(id): Path<String>,
) -> Result<Json<PlayerFile>, AppError> {
    let id = account_id(&id)?;
    let db = &state.db;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM accounts WHERE id = $1)")
        .bind(id)
        .fetch_one(db)
        .await?;
    if !exists {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "There is no such account.",
        ));
    }
    let profile = profile(db, id).await?;
    let mute = moderation::mutes_of(db, Some(id)).await?.into_iter().next();
    let warnings = moderation::warnings(db, id).await?;
    let reports_received = moderation::reports_where(db, Reports::About(id), FILE_REPORTS).await?;
    let reports_sent = moderation::reports_where(db, Reports::By(id), FILE_REPORTS).await?;
    let audit: Vec<AuditRow> = sqlx::query_as(&format!(
        "{AUDIT_ROW} WHERE l.account_id = $1 AND ($3 OR {NOT_INVITES}) \
         ORDER BY l.id DESC LIMIT $2"
    ))
    .bind(id)
    .bind(TIMELINE as i64)
    .bind(session.admin)
    .fetch_all(db)
    .await?;
    let mut timeline: Vec<TimelineItem> = audit
        .into_iter()
        .map(|row| TimelineItem {
            at: unix(row.at),
            kind: "audit",
            actor: row.actor,
            action: Some(row.action),
            details: row.details,
        })
        .chain(reports_received.iter().map(|r| report_event(r, true)))
        .chain(reports_sent.iter().map(|r| report_event(r, false)))
        .collect();
    // stable: the audit rows keep their order within a second
    timeline.sort_by_key(|item| std::cmp::Reverse(item.at));
    timeline.truncate(TIMELINE);

    let presence = presence::current(&state).await?;
    let presence = if session.admin {
        presence
    } else {
        presence.for_moderator()
    };
    let now = presence
        .players
        .into_iter()
        .find(|present| present.account_id == id);
    let spent = presence::time_by_mode(db, id, TIME_DAYS, OffsetDateTime::now_utc()).await?;
    let time = TimeSpent {
        days: TIME_DAYS,
        official: spent.official,
        realm: spent.realm,
        invite_host: session.admin.then_some(spent.invite_host),
        invite_guest: session.admin.then_some(spent.invite_guest),
    };
    let member_of: Vec<(Uuid, String, String, String, String)> = sqlx::query_as(
        "SELECT r.id, r.name, o.username::text, m.role, r.state FROM realm_members m \
         JOIN realms r ON r.id = m.realm_id JOIN accounts o ON o.id = r.owner_id \
         WHERE m.account_id = $1 AND r.state <> 'archived' ORDER BY r.name, r.id",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    let failed_logins_24h: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log \
         WHERE action = 'login_failed' AND account_id = $1 AND at > now() - interval '24 hours'",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    let certificate_expires_at: Option<OffsetDateTime> = sqlx::query_scalar(
        "SELECT max(expires_at) FROM certificates \
         WHERE account_id = $1 AND revoked_at IS NULL AND expires_at > now()",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    Ok(Json(PlayerFile {
        profile,
        mute,
        warnings,
        reports_received,
        reports_sent,
        timeline,
        now,
        time,
        member_of: member_of
            .into_iter()
            .map(|(id, name, owner, role, state)| Membership {
                id,
                name,
                owner,
                role,
                state,
            })
            .collect(),
        access: Access {
            failed_logins_24h,
            certificate_expires_at: certificate_expires_at.map(unix),
        },
    }))
}

#[derive(Debug, Serialize)]
struct AccountTotals {
    /// Every account, the deleted ones included, as the list shows them.
    total: i64,
    /// Made in the last 7 days.
    new_week: i64,
    suspended: i64,
    deleted: i64,
}

#[derive(Debug, Serialize)]
struct OpenReports {
    open: i64,
    /// The players they are about.
    players: i64,
    latest_at: Option<i64>,
}

/// The games the accounts last played with, among those used in the last [`GAME_SEEN_DAYS`].
#[derive(Debug, Serialize)]
struct Versions {
    /// The hub's `PROTOCOL_ID`.
    current: i64,
    /// Older than `current`: they cannot join the official server until updated.
    old: i64,
    /// Too old to tell their version: not counted as old.
    unknown: i64,
    seen_days: i64,
}

/// The numbers of the filters of the list.
#[derive(Debug, Serialize)]
struct FilterCounts {
    all: i64,
    online: i64,
    staff: i64,
    muted: i64,
    suspended: i64,
}

#[derive(Debug, Serialize)]
struct StaffSummary {
    admins: Vec<String>,
    moderators: Vec<String>,
    /// The accounts with the `host` role, the worlds they own (archived ones not counted) and
    /// the sum of their quotas.
    hosts: i64,
    realms_used: i64,
    realms_quota: i64,
}

/// The last 24 hours at the door. The hub keeps no history of the addresses it refused: the
/// last number is now.
#[derive(Debug, Serialize)]
struct Door {
    signups: i64,
    failed_logins: i64,
    /// The addresses whose logins are refused right now (too many failures in 15 minutes).
    limited_now: usize,
}

#[derive(Debug, Serialize)]
struct Summary {
    accounts: AccountTotals,
    /// The players online now, by mode, as the presence shows them to the session.
    online: ModeTotals,
    reports: OpenReports,
    versions: Versions,
    filters: FilterCounts,
    staff: StaffSummary,
    door: Door,
}

/// `GET /v1/admin/players/summary`: the tiles and the right column of the Players page.
async fn summary(
    State(state): State<AppState>,
    session: StaffSession,
) -> Result<Json<Summary>, AppError> {
    let db = &state.db;
    let (total, new_week, suspended, deleted): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE created_at > now() - interval '7 days'), \
             count(*) FILTER (WHERE status = 'suspended'), \
             count(*) FILTER (WHERE status = 'deleted') \
         FROM accounts",
    )
    .fetch_one(db)
    .await?;
    let presence = presence::current(&state).await?;
    let presence = if session.admin {
        presence
    } else {
        presence.for_moderator()
    };
    let mut online: Vec<Uuid> = presence.players.iter().map(|p| p.account_id).collect();
    online.sort_unstable();
    online.dedup();
    let (open, players, latest): (i64, i64, Option<OffsetDateTime>) = sqlx::query_as(
        "SELECT count(*), count(DISTINCT reported_id), max(created_at) FROM network_reports \
         WHERE resolved_at IS NULL",
    )
    .fetch_one(db)
    .await?;
    let current = rustcraft_protocol::PROTOCOL_ID as i64;
    let (old, unknown): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE g.game_protocol < $1), \
             count(*) FILTER (WHERE g.game_protocol IS NULL) \
         FROM accounts a JOIN LATERAL (SELECT s.game_protocol FROM sessions s \
             WHERE s.account_id = a.id AND s.kind = 'game' \
                 AND s.last_used_at > now() - $2 * interval '1 day' \
             ORDER BY s.last_used_at DESC LIMIT 1) g ON true \
         WHERE a.status <> 'deleted'",
    )
    .bind(current)
    .bind(GAME_SEEN_DAYS as f64)
    .fetch_one(db)
    .await?;
    let (staff, muted): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(DISTINCT account_id) FROM account_roles \
                 WHERE role IN ('admin', 'moderator')), \
             (SELECT count(*) FROM network_mutes \
                 WHERE expires_at IS NULL OR expires_at > now())",
    )
    .fetch_one(db)
    .await?;
    let names = |role: &'static str| {
        sqlx::query_scalar::<_, String>(
            "SELECT a.username::text FROM account_roles r JOIN accounts a ON a.id = r.account_id \
             WHERE r.role = $1 ORDER BY lower(a.username::text)",
        )
        .bind(role)
        .fetch_all(db)
    };
    let admins = names("admin").await?;
    let moderators = names("moderator").await?;
    let (hosts, realms_used, realms_quota): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), \
             COALESCE(sum((SELECT count(*) FROM realms o \
                 WHERE o.owner_id = a.id AND o.state <> 'archived')), 0)::bigint, \
             COALESCE(sum(a.realm_quota), 0)::bigint \
         FROM account_roles r JOIN accounts a ON a.id = r.account_id WHERE r.role = 'host'",
    )
    .fetch_one(db)
    .await?;
    let (signups, failed_logins): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM accounts WHERE created_at > now() - interval '24 hours'), \
             (SELECT count(*) FROM audit_log \
                 WHERE action = 'login_failed' AND at > now() - interval '24 hours')",
    )
    .fetch_one(db)
    .await?;
    let online_count = i64::try_from(online.len()).unwrap_or(i64::MAX);
    Ok(Json(Summary {
        accounts: AccountTotals {
            total,
            new_week,
            suspended,
            deleted,
        },
        online: presence.totals,
        reports: OpenReports {
            open,
            players,
            latest_at: latest.map(unix),
        },
        versions: Versions {
            current,
            old,
            unknown,
            seen_days: GAME_SEEN_DAYS,
        },
        filters: FilterCounts {
            all: total,
            online: online_count,
            staff,
            muted,
            suspended,
        },
        staff: StaffSummary {
            admins,
            moderators,
            hosts,
            realms_used,
            realms_quota,
        },
        door: Door {
            signups,
            failed_logins,
            limited_now: state.logins.limited_addresses(std::time::Instant::now()),
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_case_weighs_by_its_reporters_and_its_week() {
        assert_eq!(severity(1, 1), "low");
        assert_eq!(severity(2, 2), "medium");
        assert_eq!(severity(1, 2), "medium");
        assert_eq!(severity(3, 3), "high");
        assert_eq!(severity(1, 5), "high");
    }
}
