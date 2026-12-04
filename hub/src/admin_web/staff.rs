//! The Staff and rights page, an admin's only: who holds each role (`GET /v1/admin/staff`), the
//! realm creators with their realms and quota, and the sessions signed in to the web admin, which
//! an admin ends (`DELETE /v1/admin/sessions/{id}`, audited `admin_session_ended`), never their
//! own. Giving and taking back a role and the quota are the routes of the accounts
//! (`/v1/admin/accounts/{id}/roles/{role}`, `/v1/admin/accounts/{id}/quota`).

use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get},
    Json, Router,
};
use rustcraft_protocol::api::ErrorCode;
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::actor;
use crate::{
    error::AppError,
    live::Topic,
    network::moderation::AccountRef,
    sessions::{AdminSession, ADMIN_LIFETIME_HOURS},
    AppState,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/staff", get(staff))
        .route("/sessions/{id}", delete(end_session))
}

/// Someone who holds a role.
#[derive(Debug, Serialize)]
struct Holder {
    account: AccountRef,
    granted_at: i64,
    /// Who gave it, from the log (`admin:<name>`, `admin-cli`); none when the log has nothing.
    granted_by: Option<String>,
}

#[derive(Debug, Default, Serialize)]
struct Roles {
    admin: Vec<Holder>,
    moderator: Vec<Holder>,
    /// Realm creator: `host` in the database and the command line.
    host: Vec<Holder>,
}

#[derive(Debug, Serialize)]
struct RealmRef {
    id: Uuid,
    name: String,
    state: String,
}

/// A realm creator, with the realms it made that are not archived.
#[derive(Debug, Serialize)]
struct Creator {
    account: AccountRef,
    realms: Vec<RealmRef>,
    used: i64,
    quota: i32,
    since: i64,
}

#[derive(Debug, Serialize)]
struct CreatorTotals {
    /// The realms not archived, and the quotas of the creators together.
    realms: i64,
    allowed: i64,
    /// How many realms run at once at most (`--max-running`).
    max_running: u16,
}

/// A session signed in to the web admin.
#[derive(Debug, Serialize)]
struct AdminWebSession {
    id: Uuid,
    account: AccountRef,
    /// `admin` or `moderator`.
    role: &'static str,
    created_at: i64,
    last_used_at: i64,
    expires_at: i64,
    /// The session of the request.
    current: bool,
}

#[derive(Debug, Serialize)]
struct StaffPage {
    roles: Roles,
    creators: Vec<Creator>,
    totals: CreatorTotals,
    sessions: Vec<AdminWebSession>,
}

type HolderRow = (String, Uuid, String, OffsetDateTime, Option<String>);
type SessionRow = (
    Uuid,
    Uuid,
    String,
    bool,
    OffsetDateTime,
    OffsetDateTime,
    OffsetDateTime,
);

async fn staff(
    State(state): State<AppState>,
    session: AdminSession,
) -> Result<Json<StaffPage>, AppError> {
    let db = &state.db;
    let holders: Vec<HolderRow> = sqlx::query_as(
        "SELECT r.role, a.id, a.username::text, r.granted_at, \
             (SELECT l.actor FROM audit_log l WHERE l.account_id = a.id \
                 AND l.action = 'role_granted' AND l.details->>'role' = r.role \
                 ORDER BY l.id DESC LIMIT 1) \
         FROM account_roles r JOIN accounts a ON a.id = r.account_id \
         WHERE a.status <> 'deleted' ORDER BY r.granted_at, a.username",
    )
    .fetch_all(db)
    .await?;
    let mut roles = Roles::default();
    let mut host_since = HashMap::new();
    for (role, id, username, granted_at, granted_by) in holders {
        let holder = Holder {
            account: AccountRef { id, username },
            granted_at: granted_at.unix_timestamp(),
            granted_by,
        };
        match role.as_str() {
            "admin" => roles.admin.push(holder),
            "moderator" => roles.moderator.push(holder),
            "host" => {
                host_since.insert(id, holder.granted_at);
                roles.host.push(holder);
            }
            _ => {}
        }
    }
    let quotas: Vec<(Uuid, String, i32)> = sqlx::query_as(
        "SELECT a.id, a.username::text, a.realm_quota FROM accounts a \
         JOIN account_roles r ON r.account_id = a.id AND r.role = 'host' \
         WHERE a.status <> 'deleted' ORDER BY a.username",
    )
    .fetch_all(db)
    .await?;
    let ids: Vec<Uuid> = quotas.iter().map(|(id, _, _)| *id).collect();
    let realms: Vec<(Uuid, Uuid, String, String)> = sqlx::query_as(
        "SELECT owner_id, id, name, state FROM realms \
         WHERE kind = 'hosted' AND state <> 'archived' AND owner_id = ANY($1) \
         ORDER BY created_at, id",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let creators: Vec<Creator> = quotas
        .into_iter()
        .map(|(id, username, quota)| {
            let mine: Vec<RealmRef> = realms
                .iter()
                .filter(|(owner, ..)| *owner == id)
                .map(|(_, realm, name, state)| RealmRef {
                    id: *realm,
                    name: name.clone(),
                    state: state.clone(),
                })
                .collect();
            Creator {
                account: AccountRef { id, username },
                used: mine.len() as i64,
                realms: mine,
                quota,
                since: host_since.get(&id).copied().unwrap_or(0),
            }
        })
        .collect();
    let totals = CreatorTotals {
        realms: creators.iter().map(|c| c.used).sum(),
        allowed: creators.iter().map(|c| i64::from(c.quota)).sum(),
        max_running: state.realms.max_running,
    };
    let sessions: Vec<SessionRow> = sqlx::query_as(
        "SELECT s.id, a.id, a.username::text, \
             EXISTS (SELECT 1 FROM account_roles r WHERE r.account_id = a.id AND r.role = 'admin'), \
             s.created_at, s.last_used_at, \
             LEAST(s.expires_at, s.created_at + make_interval(hours => $1)) \
         FROM sessions s JOIN accounts a ON a.id = s.account_id \
         WHERE s.kind = 'admin_web' AND s.expires_at > now() \
             AND s.created_at + make_interval(hours => $1) > now() \
         ORDER BY s.last_used_at DESC",
    )
    .bind(ADMIN_LIFETIME_HOURS)
    .fetch_all(db)
    .await?;
    Ok(Json(StaffPage {
        roles,
        creators,
        totals,
        sessions: sessions
            .into_iter()
            .map(
                |(id, account, username, admin, created, used, expires)| AdminWebSession {
                    id,
                    account: AccountRef {
                        id: account,
                        username,
                    },
                    role: if admin { "admin" } else { "moderator" },
                    created_at: created.unix_timestamp(),
                    last_used_at: used.unix_timestamp(),
                    expires_at: expires.unix_timestamp(),
                    current: id == session.id,
                },
            )
            .collect(),
    }))
}

/// `DELETE /v1/admin/sessions/{id}`: ends a session of the web admin, not the admin's own (403:
/// they log out instead). 404 for no such session of the web admin. Audited
/// `admin_session_ended` on the account it was of.
async fn end_session(
    State(state): State<AppState>,
    session: AdminSession,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let missing = || AppError::new(ErrorCode::NotFound, "No session of this admin has that id.");
    let id = Uuid::parse_str(&id).map_err(|_| missing())?;
    if id == session.id {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "You cannot end your own session here: log out instead.",
        ));
    }
    let mut tx = state.db.begin().await?;
    let account: Option<Uuid> = sqlx::query_scalar(
        "DELETE FROM sessions WHERE id = $1 AND kind = 'admin_web' RETURNING account_id",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let account = account.ok_or_else(missing)?;
    actor(&session)
        .record(
            &mut tx,
            "admin_session_ended",
            Some(account),
            json!({"session_id": id.to_string()}),
        )
        .await?;
    tx.commit().await?;
    state.notify(Topic::Accounts);
    Ok(StatusCode::NO_CONTENT)
}
