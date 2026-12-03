//! The Players page of the web admin: the inbox of reports, the file of a player, and the
//! sanctions (warn, mute for a time, suspend, dismiss the reports), which an admin or a
//! moderator gives ([`StaffSession`]). A moderator does not sanction an admin or another
//! moderator, and nobody sanctions themselves.

use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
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
use uuid::Uuid;

use super::{account_id, staff_actor, unix, AuditRow, AUDIT_ROW};
use crate::{
    error::AppError,
    live::Topic,
    network::{
        moderation::{self, AccountRef, MuteItem, ReportItem, Reports, Sanction, WarningItem},
        progression, workshop,
    },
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
        .route("/accounts/{id}/file", get(file))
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
            }
        })
        .collect();
    for case in &mut cases {
        case.mute = mutes
            .iter()
            .find(|mute| mute.account.id == case.reported.id)
            .cloned();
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
    _session: StaffSession,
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
        "{AUDIT_ROW} WHERE l.account_id = $1 ORDER BY l.id DESC LIMIT $2"
    ))
    .bind(id)
    .bind(TIMELINE as i64)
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
    Ok(Json(PlayerFile {
        profile,
        mute,
        warnings,
        reports_received,
        reports_sent,
        timeline,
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
