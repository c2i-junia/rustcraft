//! The Machine page of the web admin, for admins only: the hub's deployment (the commit it
//! runs, how far behind `main`, an update or a rollback asked of the machine's updater), the CI
//! of `main` by workflow, and what the machine's probe tells ([`crate::machine`]): its health,
//! the containers of the project and their logs, the sizes of the volumes and the backups.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use rustcraft_protocol::api::{ErrorCode, UpdateStatus};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ApiQuery;
use crate::{
    error::AppError,
    github::{Commit, WorkflowRun},
    machine::{self, ProbeError},
    routes::ApiJson,
    sessions::AdminSession,
    update::{self, Request},
    AppState, HUB_COMMIT,
};

/// The word an admin types to confirm a rollback, which the page asks for too.
pub const ROLLBACK_WORD: &str = "rollback";

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/machine", get(machine))
        .route("/machine/logs/{container}", get(logs))
        .route("/machine/volumes", get(volumes))
        .route("/machine/update", post(deploy))
        .route("/machine/rollback", post(rollback))
}

/// The hub's deployment.
#[derive(Debug, Serialize)]
struct Deployment {
    commit: &'static str,
    main: Option<Commit>,
    behind: Option<u32>,
    compare_url: Option<String>,
    /// Whether the hub has an update folder: else it can neither update nor roll back.
    updates: bool,
    /// An update or a rollback is asked for or under way.
    busy: bool,
    update: Option<UpdateStatus>,
    /// The commit of the running images, as the updater built them.
    built: Option<String>,
    /// The commit of the images a rollback puts back; none before an update kept them.
    previous: Option<String>,
}

/// What the probe tells, or why it tells nothing.
#[derive(Debug, Serialize)]
struct ProbeView {
    installed: bool,
    error: Option<String>,
    /// Its `GET /v1/overview`, as it is.
    overview: Option<Value>,
}

#[derive(Debug, Serialize)]
struct MachinePage {
    hub: Deployment,
    workflows: Vec<WorkflowRun>,
    probe: ProbeView,
}

fn view(answer: Result<Value, ProbeError>) -> ProbeView {
    match answer {
        Ok(value) => ProbeView {
            installed: true,
            error: None,
            overview: Some(value),
        },
        Err(ProbeError::NotInstalled) => ProbeView {
            installed: false,
            error: None,
            overview: None,
        },
        Err(ProbeError::Refused(_, message) | ProbeError::Failed(message)) => ProbeView {
            installed: true,
            error: Some(message),
            overview: None,
        },
    }
}

/// `GET /v1/admin/machine`
async fn machine(
    State(state): State<AppState>,
    _session: AdminSession,
) -> Result<Json<MachinePage>, AppError> {
    let (repo, probe) = tokio::join!(
        state.github.state(HUB_COMMIT),
        state.probe.get("/v1/overview")
    );
    let updates = state.updates.as_deref();
    let update = updates.and_then(|updates| {
        updates
            .status()
            .inspect_err(|error| tracing::warn!(%error, "cannot read the updater's status"))
            .ok()
    });
    Ok(Json(MachinePage {
        hub: Deployment {
            commit: HUB_COMMIT,
            main: repo.main,
            behind: repo.behind,
            compare_url: repo.compare_url,
            updates: updates.is_some(),
            busy: updates.is_some_and(update::Updates::busy),
            update,
            built: updates.and_then(update::Updates::built),
            previous: updates.and_then(update::Updates::previous),
        },
        workflows: repo.workflows,
        probe: view(probe),
    }))
}

/// `GET /v1/admin/machine/volumes`: the volumes of the project and their size.
async fn volumes(
    State(state): State<AppState>,
    _session: AdminSession,
) -> Result<Json<ProbeView>, AppError> {
    Ok(Json(view(state.probe.get("/v1/volumes").await)))
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LogsQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    tail: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    q: Option<String>,
}

fn probe_error(error: ProbeError) -> AppError {
    match error {
        ProbeError::NotInstalled => AppError::new(
            ErrorCode::NotFound,
            "The probe is not installed on this machine.",
        ),
        ProbeError::Refused(404, message) => AppError::new(ErrorCode::NotFound, message),
        ProbeError::Refused(400, message) => AppError::new(ErrorCode::InvalidRequest, message),
        ProbeError::Refused(_, message) | ProbeError::Failed(message) => {
            AppError::new(ErrorCode::Internal, message)
        }
    }
}

/// `GET /v1/admin/machine/logs/{container}?tail=200&level=warn&q=text`: the last lines of a
/// container of the project. The probe checks the name and bounds the tail again.
async fn logs(
    State(state): State<AppState>,
    _session: AdminSession,
    Path(container): Path<String>,
    ApiQuery(query): ApiQuery<LogsQuery>,
) -> Result<Json<Value>, AppError> {
    if !machine::is_project_container(&container) {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "There is no such container of the project.",
        ));
    }
    let query = serde_urlencoded::to_string(&query)
        .map_err(|_| AppError::new(ErrorCode::InvalidRequest, "The query does not encode."))?;
    let path = if query.is_empty() {
        format!("/v1/logs/{container}")
    } else {
        format!("/v1/logs/{container}?{query}")
    };
    state.probe.get(&path).await.map(Json).map_err(probe_error)
}

#[derive(Debug, Serialize)]
pub(super) struct Asked {
    id: String,
}

fn actor(session: &AdminSession) -> String {
    super::actor(session).name().to_owned()
}

/// `POST /v1/admin/machine/update` and `POST /v1/admin/releases/deploy`: as `POST /v1/update`,
/// from the web admin: the updater fetches `main`, builds and restarts. Audited as
/// `hub_update_requested`.
pub(super) async fn deploy(
    State(state): State<AppState>,
    session: AdminSession,
) -> Result<(StatusCode, Json<Asked>), AppError> {
    let id = update::ask(
        &state,
        Request::Update,
        session.account_id,
        &actor(&session),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(Asked { id })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RollbackBody {
    /// [`ROLLBACK_WORD`], typed by the admin.
    confirm: String,
}

/// `POST /v1/admin/machine/rollback` and `POST /v1/admin/releases/rollback` with
/// `{"confirm": "rollback"}`: the updater puts the
/// `:previous` images back and restarts the hub on them. A migration is not undone. Audited as
/// `hub_rollback_requested`, with the commits.
pub(super) async fn rollback(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(body): ApiJson<RollbackBody>,
) -> Result<(StatusCode, Json<Asked>), AppError> {
    if body.confirm.trim() != ROLLBACK_WORD {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            format!("Type “{ROLLBACK_WORD}” to confirm."),
        ));
    }
    let id = update::ask(
        &state,
        Request::Rollback,
        session.account_id,
        &actor(&session),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(Asked { id })))
}
