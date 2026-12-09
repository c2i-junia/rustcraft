//! The Releases page of the web admin, for admins only: from the code on `main` to what the
//! players run. The chain of four steps (`main` on GitHub, its CI, the hub, the players'
//! games), the history of the deployments ([`crate::deployments`]), the CI of `main` by
//! workflow, and which protocol each part speaks. Deploy and Roll back are those of the Machine
//! page ([`super::machine`]), under this page's path too.

use std::collections::HashMap;

use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use rustcraft_protocol::{api::UpdateStatus, PROTOCOL_ID};
use serde::Serialize;
use time::OffsetDateTime;

use super::machine;
use crate::{
    deployments::{self, Deployment, GameCount, RequestedBy},
    error::AppError,
    github::{Commit, WorkflowRun},
    sessions::AdminSession,
    telemetry::bridges::{self, Verdict},
    update, AppState,
};

/// The deployments the page lists.
pub const DEPLOYMENTS: i64 = 20;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/releases", get(releases))
        .route("/releases/deploy", post(machine::deploy))
        .route("/releases/rollback", post(machine::rollback))
}

/// Step 2: the CI of the last commit of `main`.
#[derive(Debug, Serialize)]
struct CiStep {
    /// `failure` when a workflow of the commit failed, else `running`, else `success`, else
    /// `other`; none when GitHub did not tell.
    state: Option<String>,
    /// The commit its workflows ran on.
    sha: Option<String>,
    /// The workflows of that commit, and how many failed or run.
    total: usize,
    failing: usize,
    running: usize,
    /// The page of the first that failed, else of the first.
    url: Option<String>,
}

/// Step 3: the hub.
#[derive(Debug, Serialize)]
struct HubStep {
    /// The commit the machine runs ([`AppState::deployed_commit`]): the hub's own is older
    /// after updates that changed none of its files.
    commit: String,
    protocol: u64,
    /// When this hub started, Unix seconds.
    up_since: Option<i64>,
    /// The commits of `main` it lacks, and their page.
    behind: Option<u32>,
    compare_url: Option<String>,
    /// The deployment it runs (`result` `running`): when it ended and who asked.
    deployed_at: Option<i64>,
    deployed_by: Option<RequestedBy>,
}

/// Step 4: the players' games.
#[derive(Debug, Serialize)]
struct GamesStep {
    /// The accounts seen in the last 7 days.
    active: i64,
    /// Those of them whose game speaks the hub's protocol.
    current: i64,
    /// Those whose game speaks an older one.
    older: i64,
    /// Those whose game does not tell (older than the header, or a session not used since it
    /// was opened): neither current nor older, as far as the hub knows.
    unknown: i64,
    /// When the last of the `older` was seen, Unix seconds.
    older_last_seen_at: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Chain {
    /// Step 1: the last commit of `main`; none when GitHub did not tell.
    main: Option<Commit>,
    ci: CiStep,
    hub: HubStep,
    games: GamesStep,
}

/// What Deploy and Roll back need.
#[derive(Debug, Serialize)]
struct Actions {
    /// Whether the hub has an update folder: else it can neither deploy nor roll back.
    updates: bool,
    /// A deployment is asked for or under way.
    busy: bool,
    /// The updater's status, as `GET /v1/update`.
    update: Option<UpdateStatus>,
    /// The commit of the running images, as the updater built them: Deploy is "up to date"
    /// when it is that of `main`.
    built: Option<String>,
    /// The commit Roll back goes back to; none before an update kept one.
    previous: Option<String>,
}

/// The protocol of the players' games of one protocol.
#[derive(Debug, Serialize)]
struct GameProtocol {
    #[serde(flatten)]
    count: GameCount,
    /// Whether it is the hub's.
    current: bool,
}

#[derive(Debug, Serialize)]
struct Protocols {
    /// The hub's `PROTOCOL_ID`.
    hub: u64,
    /// The image of the official server and the realms: built with the hub, from the same
    /// commit, so of the hub's protocol (a world running since before a rollback keeps its
    /// image until it stops).
    servers: u64,
    /// The active players' games by protocol, the highest first, the unknown last.
    games: Vec<GameProtocol>,
}

#[derive(Debug, Serialize)]
struct ReleasesPage {
    chain: Chain,
    actions: Actions,
    /// The latest [`DEPLOYMENTS`], the latest first; the steps of the last one are those of
    /// the first.
    deployments: Vec<Deployment>,
    /// The last run of each workflow of `main`, by name.
    workflows: Vec<WorkflowRun>,
    /// What the performance telemetry says of the commit each deployment brought, by the id
    /// of the deployment: against the commit played before it.
    performance: HashMap<String, Verdict>,
    protocols: Protocols,
}

/// The CI of the commit `sha` (that of `main`), from the last run of each workflow.
fn ci_step(sha: Option<&str>, workflows: &[WorkflowRun]) -> CiStep {
    let sha = sha.map(str::to_owned);
    let runs: Vec<&WorkflowRun> = workflows
        .iter()
        .filter(|run| Some(&run.sha) == sha.as_ref())
        .collect();
    let count = |state: &str| runs.iter().filter(|run| run.state == state).count();
    let state = ["failure", "running", "success", "other"]
        .into_iter()
        .find(|state| count(state) > 0)
        .map(str::to_owned);
    let url = runs
        .iter()
        .find(|run| run.state == "failure")
        .or(runs.first())
        .map(|run| run.url.clone());
    CiStep {
        state,
        total: runs.len(),
        failing: count("failure"),
        running: count("running"),
        url,
        sha,
    }
}

/// `GET /v1/admin/releases`
async fn releases(
    State(state): State<AppState>,
    _session: AdminSession,
) -> Result<Json<ReleasesPage>, AppError> {
    let commit = state.deployed_commit();
    let repo = state.github.state(&commit).await;
    let deployments = deployments::list(&state.db, DEPLOYMENTS).await?;
    let shas: Vec<&str> = deployments
        .iter()
        .filter_map(|row| row.to.as_deref())
        .collect();
    let verdicts = bridges::verdicts(&state.db, &shas, OffsetDateTime::now_utc()).await?;
    let performance = deployments
        .iter()
        .filter_map(|row| Some((row.id.clone(), verdicts.get(row.to.as_deref()?)?.clone())))
        .collect();
    let games = deployments::games(&state.db).await?;
    let updates = state.updates.as_deref();
    let update = updates.and_then(|updates| {
        updates
            .status()
            .inspect_err(|error| tracing::warn!(%error, "cannot read the updater's status"))
            .ok()
    });
    let running = deployments.iter().find(|row| row.result == "running");
    let hub_protocol = PROTOCOL_ID as i64;
    let active = games.iter().map(|game| game.accounts).sum();
    let current = games
        .iter()
        .filter(|game| game.protocol == Some(hub_protocol))
        .map(|game| game.accounts)
        .sum();
    let older: Vec<&GameCount> = games
        .iter()
        .filter(|game| {
            game.protocol
                .is_some_and(|protocol| protocol < hub_protocol)
        })
        .collect();
    let chain = Chain {
        // the CI of `main`, or of the last commit that has runs when GitHub did not tell `main`
        ci: ci_step(
            repo.main
                .as_ref()
                .map(|main| main.sha.as_str())
                .or(repo.ci.as_ref().map(|ci| ci.sha.as_str())),
            &repo.workflows,
        ),
        main: repo.main,
        hub: HubStep {
            commit,
            protocol: PROTOCOL_ID,
            up_since: deployments::started_at(),
            behind: repo.behind,
            compare_url: repo.compare_url,
            deployed_at: running.and_then(|row| row.finished_at),
            deployed_by: running.and_then(|row| row.requested_by.clone()),
        },
        games: GamesStep {
            active,
            current,
            older: older.iter().map(|game| game.accounts).sum(),
            unknown: games
                .iter()
                .filter(|game| game.protocol.is_none())
                .map(|game| game.accounts)
                .sum(),
            older_last_seen_at: older.iter().map(|game| game.last_seen_at).max(),
        },
    };
    Ok(Json(ReleasesPage {
        chain,
        actions: Actions {
            updates: updates.is_some(),
            busy: updates.is_some_and(update::Updates::busy),
            update,
            built: updates.and_then(update::Updates::built),
            previous: updates.and_then(update::Updates::previous),
        },
        deployments,
        workflows: repo.workflows,
        performance,
        protocols: Protocols {
            hub: PROTOCOL_ID,
            servers: PROTOCOL_ID,
            games: games
                .into_iter()
                .map(|count| GameProtocol {
                    current: count.protocol == Some(hub_protocol),
                    count,
                })
                .collect(),
        },
    }))
}
