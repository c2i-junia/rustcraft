//! `GET /v1/admin/pulse`: the first page of the web admin. The state of each brick (the hub and
//! its repository, the official server, the hosted worlds), what needs an admin's attention, the
//! gravest first, and the feed of the network ([`crate::feed`]). A moderator reads it too, with
//! only what it deals with or may look at among what needs attention.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{extract::State, Json};
use rustcraft_protocol::api::{UpdateState, UpdateStatus};
use serde::Serialize;

use crate::{
    error::AppError,
    feed::{self, FeedItem, FEED_LINES},
    github::{CiRun, Commit},
    machine::Health,
    sessions::StaffSession,
    status::{network_now, LobbyState},
    AppState,
};

/// The hub: the commit it runs, how far it is behind `main`, the CI of `main`, and the update
/// under way or the last one.
#[derive(Debug, Serialize)]
struct HubBrick {
    /// The commit the machine runs ([`AppState::deployed_commit`]).
    commit: String,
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
    /// `ci_failed`, `update_failed`, `disk_full`, `backup_old`, `reports`, `worlds_failed`,
    /// `network_failed`, `network_full`, `worlds_full`, `hub_behind`.
    kind: &'static str,
    title: String,
    detail: Option<String>,
    /// A path of the admin (`/worlds?state=failed`) or a page elsewhere (`https://…`).
    href: String,
    /// The label of the button that leads there.
    action: &'static str,
}

/// The machine, as its probe tells it; for an admin only.
#[derive(Debug, Serialize)]
struct MachineBrick {
    /// Bytes.
    memory_used: Option<u64>,
    memory_total: Option<u64>,
    /// From 0 to 1.
    disk_used: Option<f64>,
    /// When the last daily dump was written, Unix seconds.
    last_backup: Option<u64>,
    backups_kept: usize,
}

/// The accounts and their sessions; for an admin only.
#[derive(Debug, Serialize, sqlx::FromRow)]
struct AccountsBrick {
    /// The accounts not deleted.
    accounts: i64,
    /// The sessions not expired, game and web admin.
    sessions: i64,
}

/// The relay of friend invites now; for an admin only. Never a code nor who joined whom.
#[derive(Debug, Serialize)]
struct RelayBrick {
    /// Whether the hub runs a relay.
    enabled: bool,
    /// The address the games are given (`relay.example:24000`).
    address: Option<String>,
    /// The invitations open, of `max_sessions`.
    open: usize,
    max_sessions: usize,
    /// The friends in them now.
    friends: usize,
    /// Bytes a second, over the last seconds, all invitations together.
    rate: f64,
}

#[derive(Debug, Serialize)]
pub(super) struct Pulse {
    hub: HubBrick,
    network: NetworkBrick,
    worlds: WorldsBrick,
    attention: Vec<Attention>,
    feed: Vec<FeedItem>,
    /// For an admin only: null for a moderator, and `machine` without the probe.
    machine: Option<MachineBrick>,
    accounts: Option<AccountsBrick>,
    relay: Option<RelayBrick>,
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
    // the machine is an admin's: a moderator's Pulse does not ask the probe
    let machine = async {
        if session.admin {
            state.probe.health().await
        } else {
            None
        }
    };
    let commit = state.deployed_commit();
    let (repo, machine) = tokio::join!(state.github.state(&commit), machine);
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
            href: "/releases".into(),
            action: "See the CI",
        });
    }
    if let Some(update) = update.as_ref().filter(|u| u.state == UpdateState::Failed) {
        attention.push(Attention {
            severity: Severity::Critical,
            kind: "update_failed",
            title: "The last update of the hub failed".into(),
            detail: update.error.clone(),
            href: "/releases".into(),
            action: "See the log",
        });
    }
    if let Some(machine) = &machine {
        attention.extend(machine_attention(machine, now_seconds()));
    }
    let accounts = if session.admin {
        Some(
            sqlx::query_as(
                "SELECT (SELECT count(*) FROM accounts WHERE status <> 'deleted') AS accounts, \
                     (SELECT count(*) FROM sessions WHERE expires_at > now()) AS sessions",
            )
            .fetch_one(db)
            .await?,
        )
    } else {
        None
    };
    let relay = session.admin.then(|| {
        let snapshot = state.relay.snapshot();
        RelayBrick {
            enabled: snapshot.enabled,
            address: state.relay.public().map(str::to_owned),
            open: snapshot.sessions.len(),
            max_sessions: snapshot.max_sessions,
            friends: snapshot
                .sessions
                .iter()
                .map(|session| session.guests.len())
                .sum(),
            rate: snapshot.sessions.iter().map(|session| session.rate).sum(),
        }
    });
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
            title: format!("{} failed", plural(worlds.failed, "realm", "realms")),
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
            title: "Realms use all their slots".into(),
            detail: Some(format!("{} of {}", worlds.slots_used, worlds.max_running)),
            href: "/worlds".into(),
            action: "Open them",
        });
    }
    if let Some(behind @ 1..) = repo.behind {
        attention.push(Attention {
            severity: Severity::Notice,
            kind: "hub_behind",
            title: format!(
                "The hub is {} behind main",
                plural(behind, "commit", "commits")
            ),
            detail: Some(format!("It runs {}", short(&commit))),
            href: "/releases".into(),
            action: "Deploy",
        });
    }
    // stable: in the order above within a severity
    attention.sort_by_key(|item| item.severity);
    if !session.admin {
        attention.retain(|item| MODERATOR_ATTENTION.contains(&item.kind));
    }

    Ok(Json(Pulse {
        hub: HubBrick {
            commit,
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
        machine: machine.map(|machine| MachineBrick {
            memory_used: machine.memory_used,
            memory_total: machine.memory_total,
            disk_used: machine.disk_used,
            last_backup: machine.last_backup,
            backups_kept: machine.backups_kept,
        }),
        accounts,
        relay,
    }))
}

/// The share of the disk of Docker's data used past which the Pulse warns.
pub const DISK_FULL: f64 = 0.85;
/// The age of the last daily dump past which the Pulse warns.
pub const BACKUP_OLD: Duration = Duration::from_secs(36 * 3600);

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// What needs attention on the machine, as its probe tells it at `now` (Unix seconds): a disk
/// nearly full, a last backup too old (or none).
fn machine_attention(machine: &Health, now: u64) -> Vec<Attention> {
    let mut attention = Vec::new();
    if let Some(used) = machine.disk_used.filter(|used| *used > DISK_FULL) {
        attention.push(Attention {
            severity: Severity::Warning,
            kind: "disk_full",
            title: format!("The disk is {:.0} % full", used * 100.0),
            detail: Some("Docker's images, volumes and logs share it".into()),
            href: "/machine".into(),
            action: "See the machine",
        });
    }
    let old = match machine.last_backup {
        None => Some("No daily backup of the database yet".to_owned()),
        Some(at) if now.saturating_sub(at) > BACKUP_OLD.as_secs() => Some(format!(
            "The last backup of the database is {} hours old",
            now.saturating_sub(at) / 3600
        )),
        Some(_) => None,
    };
    if let Some(title) = old {
        attention.push(Attention {
            severity: Severity::Warning,
            kind: "backup_old",
            title,
            detail: (!machine.backups_readable)
                .then(|| "The probe cannot read the backups folder".to_owned()),
            href: "/machine".into(),
            action: "See the backups",
        });
    }
    attention
}

/// The first 8 characters of a commit id.
fn short(sha: &str) -> &str {
    sha.get(..8).unwrap_or(sha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_needs_attention_for_a_full_disk_or_an_old_backup() {
        let hour = 3600;
        let now = 100 * hour;
        let fine = Health {
            disk_used: Some(0.5),
            last_backup: Some(now - 20 * hour),
            backups_readable: true,
            ..Default::default()
        };
        assert!(machine_attention(&fine, now).is_empty());
        let full = Health {
            disk_used: Some(0.9),
            ..fine
        };
        let kinds: Vec<_> = machine_attention(&full, now)
            .iter()
            .map(|item| item.kind)
            .collect();
        assert_eq!(kinds, ["disk_full"]);
        let old = Health {
            disk_used: Some(0.5),
            last_backup: Some(now - 40 * hour),
            backups_readable: true,
            ..Default::default()
        };
        let items = machine_attention(&old, now);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, "backup_old");
        assert!(items[0].title.contains("40 hours"));
        let none = Health {
            disk_used: None,
            last_backup: None,
            backups_readable: false,
            ..Default::default()
        };
        let items = machine_attention(&none, now);
        assert_eq!(items[0].kind, "backup_old");
        assert!(items[0].detail.is_some());
        assert!(items.iter().all(|item| item.href == "/machine"));
    }
}
