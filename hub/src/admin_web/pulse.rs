//! `GET /v1/admin/pulse`: the first page of the web admin. The state of each brick (the hub and
//! its repository, the official server, the hosted worlds), what needs an admin's attention, the
//! gravest first, and the feed of the network ([`crate::feed`]). A moderator reads it too, with
//! only what it deals with or may look at among what needs attention.

use axum::{extract::State, Json};
use rustcraft_protocol::api::{UpdateState, UpdateStatus};
use serde::Serialize;

use crate::{
    error::AppError,
    feed::{self, FeedItem, FEED_LINES},
    github::{CiRun, Commit},
    sessions::StaffSession,
    status::{network_now, LobbyState},
    AppState, HUB_COMMIT,
};

/// The hub: the commit it runs, how far it is behind `main`, the CI of `main`, and the update
/// under way or the last one.
#[derive(Debug, Serialize)]
struct HubBrick {
    commit: &'static str,
    main: Option<Commit>,
    /// The commits of `main` the hub lacks; none when GitHub or the hub's commit is unknown.
    behind: Option<u32>,
    compare_url: Option<String>,
    ci: Option<CiRun>,
    /// None when the hub does not update itself.
    update: Option<UpdateStatus>,
}

/// The official server.
#[derive(Debug, Serialize)]
struct NetworkBrick {
    lobby: LobbyState,
    /// Its realms that hold a slot, of `slots`.
    slots_used: u32,
    slots: u16,
    players: u32,
    /// The most players online today (UTC).
    peak_today: u32,
    games: u32,
    /// Its instances that failed in the last 24 hours.
    failed: u32,
}

/// The hosted worlds.
#[derive(Debug, Serialize)]
struct WorldsBrick {
    running: u32,
    starting: u32,
    failed: u32,
    /// Those that hold a slot, of `max_running`.
    slots_used: u32,
    max_running: u16,
}

/// How grave a thing to look at is, the gravest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
enum Severity {
    Critical,
    Warning,
    Notice,
}

/// A thing that needs an admin's attention, and where to deal with it.
#[derive(Debug, Serialize)]
struct Attention {
    severity: Severity,
    /// `ci_failed`, `update_failed`, `reports`, `worlds_failed`, `network_failed`,
    /// `network_full`, `worlds_full`, `hub_behind`.
    kind: &'static str,
    title: String,
    detail: Option<String>,
    /// A path of the admin (`/worlds?state=failed`) or a page elsewhere (`https://…`).
    href: String,
    /// The label of the button that leads there.
    action: &'static str,
}

#[derive(Debug, Serialize)]
pub(super) struct Pulse {
    hub: HubBrick,
    network: NetworkBrick,
    worlds: WorldsBrick,
    attention: Vec<Attention>,
    feed: Vec<FeedItem>,
}

/// What needs attention that a moderator sees: the reports, and the official server, which it
/// reads.
const MODERATOR_ATTENTION: [&str; 3] = ["reports", "network_failed", "network_full"];

fn count(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(0)
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub(super) async fn pulse(
    State(state): State<AppState>,
    session: StaffSession,
) -> Result<Json<Pulse>, AppError> {
    let db = &state.db;
    let repo = state.github.state(HUB_COMMIT).await;
    let update = state.updates.as_deref().and_then(|updates| {
        updates
            .status()
            .inspect_err(|error| tracing::warn!(%error, "cannot read the updater's status"))
            .ok()
    });
    let now = network_now(&state).await?;
    #[derive(sqlx::FromRow)]
    struct Counts {
        network_slots: i64,
        network_failed: i64,
        hosted_running: i64,
        hosted_starting: i64,
        hosted_failed: i64,
        hosted_slots: i64,
        reports: i64,
    }
    let counts: Counts = sqlx::query_as(
        "SELECT \
             count(*) FILTER (WHERE kind <> 'hosted' AND slot IS NOT NULL) AS network_slots, \
             count(*) FILTER (WHERE kind <> 'hosted' AND state = 'failed' \
                 AND state_changed_at > now() - interval '24 hours') AS network_failed, \
             count(*) FILTER (WHERE kind = 'hosted' AND state = 'running') AS hosted_running, \
             count(*) FILTER (WHERE kind = 'hosted' AND state = 'starting') AS hosted_starting, \
             count(*) FILTER (WHERE kind = 'hosted' AND state = 'failed') AS hosted_failed, \
             count(*) FILTER (WHERE kind = 'hosted' AND slot IS NOT NULL) AS hosted_slots, \
             (SELECT count(*) FROM network_reports WHERE resolved_at IS NULL) AS reports \
         FROM realms",
    )
    .fetch_one(db)
    .await?;
    let network = NetworkBrick {
        lobby: now.lobby,
        slots_used: count(counts.network_slots),
        slots: state.realms.network_max_running,
        players: now.players,
        peak_today: feed::peak_today(db).await?.max(now.players),
        games: now.games,
        failed: count(counts.network_failed),
    };
    let worlds = WorldsBrick {
        running: count(counts.hosted_running),
        starting: count(counts.hosted_starting),
        failed: count(counts.hosted_failed),
        slots_used: count(counts.hosted_slots),
        max_running: state.realms.max_running,
    };

    let mut attention = Vec::new();
    if let Some(ci) = repo.ci.as_ref().filter(|ci| ci.failed()) {
        attention.push(Attention {
            severity: Severity::Critical,
            kind: "ci_failed",
            title: "The CI is red on main".into(),
            detail: Some(format!("{} failed on {}", ci.name, short(&ci.sha))),
            href: ci.url.clone(),
            action: "Open the run",
        });
    }
    if let Some(update) = update.as_ref().filter(|u| u.state == UpdateState::Failed) {
        attention.push(Attention {
            severity: Severity::Critical,
            kind: "update_failed",
            title: "The last update of the hub failed".into(),
            detail: update.error.clone(),
            href: "/audit?action=hub_update_requested".into(),
            action: "See the log",
        });
    }
    let reports = count(counts.reports);
    if reports > 0 {
        attention.push(Attention {
            severity: Severity::Warning,
            kind: "reports",
            title: format!("{} to read", plural(reports, "open report", "open reports")),
            detail: None,
            href: "/accounts".into(),
            action: "Read them",
        });
    }
    if worlds.failed > 0 {
        attention.push(Attention {
            severity: Severity::Warning,
            kind: "worlds_failed",
            title: format!(
                "{} failed",
                plural(worlds.failed, "hosted world", "hosted worlds")
            ),
            detail: None,
            href: "/worlds?state=failed".into(),
            action: "See them",
        });
    }
    if network.failed > 0 {
        attention.push(Attention {
            severity: Severity::Warning,
            kind: "network_failed",
            title: format!(
                "{} of the official server failed today",
                plural(network.failed, "instance", "instances")
            ),
            detail: None,
            href: "/network".into(),
            action: "See them",
        });
    }
    if network.slots > 0 && network.slots_used >= u32::from(network.slots) {
        attention.push(Attention {
            severity: Severity::Warning,
            kind: "network_full",
            title: "The official server uses all its slots".into(),
            detail: Some(format!(
                "{} of {}: new games wait for a free one",
                network.slots_used, network.slots
            )),
            href: "/network".into(),
            action: "Open it",
        });
    }
    if worlds.max_running > 0 && worlds.slots_used >= u32::from(worlds.max_running) {
        attention.push(Attention {
            severity: Severity::Notice,
            kind: "worlds_full",
            title: "Hosted worlds use all their slots".into(),
            detail: Some(format!("{} of {}", worlds.slots_used, worlds.max_running)),
            href: "/worlds".into(),
            action: "Open them",
        });
    }
    if let (Some(behind @ 1..), Some(url)) = (repo.behind, repo.compare_url.as_ref()) {
        attention.push(Attention {
            severity: Severity::Notice,
            kind: "hub_behind",
            title: format!(
                "The hub is {} behind main",
                plural(behind, "commit", "commits")
            ),
            detail: Some(format!("It runs {}", short(HUB_COMMIT))),
            href: url.clone(),
            action: "Compare",
        });
    }
    // stable: in the order above within a severity
    attention.sort_by_key(|item| item.severity);
    if !session.admin {
        attention.retain(|item| MODERATOR_ATTENTION.contains(&item.kind));
    }

    Ok(Json(Pulse {
        hub: HubBrick {
            commit: HUB_COMMIT,
            main: repo.main,
            behind: repo.behind,
            compare_url: repo.compare_url,
            ci: repo.ci,
            update,
        },
        network,
        worlds,
        attention,
        feed: feed::latest(db, FEED_LINES).await?,
    }))
}

/// The first 8 characters of a commit id.
fn short(sha: &str) -> &str {
    sha.get(..8).unwrap_or(sha)
}
