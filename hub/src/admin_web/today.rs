//! `GET /v1/admin/today`: the Map's column "Today", the last 24 hours in a few lines, the
//! latest first. It mixes the feed of the network ([`crate::feed`]) with what happened worth
//! telling that the hub knows: the lobby woke up, realms started or failed, the deployments of
//! the hub, and the invitations of friends.
//!
//! What a line may say: an invitation open now names its host, as the admin sees it live; those
//! of the day that are over are one line of totals, never who joined whom; a code never shows.
//! A moderator gets the feed and the official server only.

use axum::{extract::State, Json};
use serde::Serialize;
use time::OffsetDateTime;

use crate::{deployments, error::AppError, sessions::StaffSession, AppState};

/// How far back "today" goes, in hours.
pub const HOURS: i64 = 24;
/// The most lines.
pub const LINES: usize = 40;

/// A line of the day.
#[derive(Debug, Serialize)]
pub(super) struct Line {
    /// Unix seconds.
    at: i64,
    /// `record`, `night`, `peak` (the feed); `lobby_woke`, `realm_started`, `realm_failed`,
    /// `deployed`, `deploy_failed`, `invite_open`, `invites_over`.
    kind: String,
    text: String,
    /// A path of the admin that tells more, when there is one.
    href: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub(super) struct Today {
    /// Unix seconds: the start of the window.
    since: i64,
    lines: Vec<Line>,
}

fn unix(at: OffsetDateTime) -> i64 {
    at.unix_timestamp()
}

/// `GET /v1/admin/today` (StaffSession).
pub(super) async fn today(
    State(state): State<AppState>,
    session: StaffSession,
) -> Result<Json<Today>, AppError> {
    let db = &state.db;
    let since = OffsetDateTime::now_utc() - time::Duration::hours(HOURS);
    let mut lines = Vec::new();

    let feed: Vec<(OffsetDateTime, String, String)> = sqlx::query_as(
        "SELECT at, kind, text FROM admin_feed WHERE at > $1 ORDER BY at DESC LIMIT 40",
    )
    .bind(since)
    .fetch_all(db)
    .await?;
    lines.extend(feed.into_iter().map(|(at, kind, text)| Line {
        at: unix(at),
        kind,
        text,
        href: Some("/official"),
    }));

    let lobby: Option<OffsetDateTime> = sqlx::query_scalar(
        "SELECT max(state_changed_at) FROM realms \
         WHERE kind = 'lobby' AND state = 'running' AND state_changed_at > $1",
    )
    .bind(since)
    .fetch_one(db)
    .await?;
    if let Some(at) = lobby {
        lines.push(Line {
            at: unix(at),
            kind: "lobby_woke".into(),
            text: "The lobby woke up".into(),
            href: Some("/official"),
        });
    }

    if session.admin {
        // the realms as they stand: started today and still running, or failed today
        let realms: Vec<(OffsetDateTime, String, String, Option<String>)> = sqlx::query_as(
            "SELECT r.state_changed_at, r.state, r.name, o.username::text FROM realms r \
             LEFT JOIN accounts o ON o.id = r.owner_id \
             WHERE r.kind = 'hosted' AND r.state IN ('running', 'failed') \
                 AND r.state_changed_at > $1",
        )
        .bind(since)
        .fetch_all(db)
        .await?;
        lines.extend(realms.into_iter().map(|(at, realm_state, name, owner)| {
            match realm_state.as_str() {
                "failed" => Line {
                    at: unix(at),
                    kind: "realm_failed".into(),
                    text: format!("{name} failed to start"),
                    href: Some("/realms"),
                },
                _ => Line {
                    at: unix(at),
                    kind: "realm_started".into(),
                    text: match owner {
                        Some(owner) => format!("{name} started, by {owner}"),
                        None => format!("{name} started"),
                    },
                    href: Some("/realms"),
                },
            }
        }));

        for deployment in deployments::list(db, 20).await? {
            let Some(at) = deployment.started_at.filter(|at| *at > unix(since)) else {
                continue;
            };
            let by = deployment
                .requested_by
                .as_ref()
                .and_then(|by| by.username.clone())
                .map(|name| format!(", by {name}"))
                .unwrap_or_default();
            let to = deployment
                .to
                .as_deref()
                .map(|to| &to[..to.len().min(7)])
                .unwrap_or("?");
            let (kind, text) = match deployment.result.as_str() {
                "running" | "replaced" if deployment.kind == "rollback" => {
                    ("deployed", format!("Rolled back to {to}{by}"))
                }
                "running" | "replaced" => ("deployed", format!("Deployed {to}{by}")),
                "up_to_date" => ("deployed", format!("Deployed main, already up to date{by}")),
                "in_progress" => ("deployed", format!("Deploying {to}{by}")),
                "went_back" => (
                    "deploy_failed",
                    format!("A deployment of {to} went back by itself{by}"),
                ),
                _ => ("deploy_failed", format!("A deployment of {to} failed{by}")),
            };
            lines.push(Line {
                at,
                kind: kind.into(),
                text,
                href: Some("/releases"),
            });
        }

        // the invitations open now, by their host, as the admin sees them live
        let open: Vec<(OffsetDateTime, String)> = sqlx::query_as(
            "SELECT p.started_at, a.username::text FROM presence_spans p \
             JOIN accounts a ON a.id = p.account_id \
             WHERE p.mode = 'invite_host' AND p.ended_at IS NULL AND p.started_at > $1",
        )
        .bind(since)
        .fetch_all(db)
        .await?;
        lines.extend(open.into_iter().map(|(at, host)| Line {
            at: unix(at),
            kind: "invite_open".into(),
            text: format!("{host} started inviting friends"),
            href: Some("/invites"),
        }));
        // those over: totals only
        let over: (i64, Option<i64>, Option<OffsetDateTime>) = sqlx::query_as(
            "SELECT count(*), sum(friends)::bigint, max(closed_at) FROM relay_sessions \
             WHERE closed_at > $1",
        )
        .bind(since)
        .fetch_one(db)
        .await?;
        if let (count @ 1.., friends, Some(at)) = over {
            let friends = friends.unwrap_or(0);
            lines.push(Line {
                at: unix(at),
                kind: "invites_over".into(),
                text: format!(
                    "{count} {} of friends over today, {friends} {} in all",
                    if count == 1 {
                        "invitation"
                    } else {
                        "invitations"
                    },
                    if friends == 1 { "friend" } else { "friends" }
                ),
                href: Some("/invites"),
            });
        }
    }

    lines.sort_by_key(|line| std::cmp::Reverse(line.at));
    lines.truncate(LINES);
    Ok(Json(Today {
        since: unix(since),
        lines,
    }))
}
