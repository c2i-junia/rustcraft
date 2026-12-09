//! Updates of the hub by its admins. The hub cannot update itself: it runs in a container that
//! sees neither Docker nor the checkout. An admin asks (`POST /v1/update`), the hub leaves a
//! request file in `request/` of the update folder (`--update-dir`), and the updater of the
//! machine (`deploy/systemd/rustcraft-update.sh`, which systemd starts when the file appears) fetches,
//! builds and restarts, writing its progress to `status.json` there. `GET /v1/update` serves
//! that file, as the reverse proxy does while the hub restarts.
//!
//! An admin may also ask the updater to go back to the images it kept of the version before
//! (`request/rollback`, from the web admin's Releases page): it puts the `:previous` images back
//! and restarts the hub on them, with the same `status.json`. Each request is audited.

use std::{
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use rand::RngCore;
use rustcraft_protocol::api::{ErrorCode, StartUpdateResponse, UpdateState, UpdateStatus};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{audit, error::AppError, live::Topic, sessions::Session, AppState};

/// The file the updater writes its progress to, in the update folder.
pub const STATUS_FILE: &str = "status.json";
/// The folder of the requests, the only one the hub writes to, and the request in it.
pub const REQUEST_DIR: &str = "request";
pub const REQUEST_FILE: &str = "update";
pub const ROLLBACK_FILE: &str = "rollback";
/// The commit of the running images, and of the `:previous` ones, as the updater writes them.
pub const BUILT_FILE: &str = "built";
pub const PREVIOUS_FILE: &str = "previous";

/// A status still `running` this long after it started is that of an updater that died without
/// a word (killed, or the machine rebooted): the hub no longer waits for it.
pub const STALE_AFTER: Duration = Duration::from_secs(3 * 3600);

/// The update folder shared with the machine's updater.
#[derive(Clone, Debug)]
pub struct Updates {
    dir: PathBuf,
}

impl Updates {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The updater's status; `idle` when it has written none yet.
    pub fn status(&self) -> io::Result<UpdateStatus> {
        match std::fs::read(self.dir.join(STATUS_FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(idle()),
            Err(error) => Err(error),
        }
    }

    /// The updater's status as the history of deployments reads it; none when it has written
    /// none yet.
    pub fn record(&self) -> io::Result<Option<UpdaterRecord>> {
        match std::fs::read(self.dir.join(STATUS_FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn request_path(&self, kind: Request) -> PathBuf {
        self.dir.join(REQUEST_DIR).join(kind.file())
    }

    /// Whether an update or a rollback is asked for or under way: then no other is asked for.
    pub fn busy(&self) -> bool {
        [Request::Update, Request::Rollback]
            .iter()
            .any(|&kind| self.request_path(kind).exists())
            || self.status().is_ok_and(|status| running(&status, now()))
    }

    /// Whether the updater is switching to other images: then the worlds do not start (see
    /// [`switching`]).
    pub fn switching(&self) -> bool {
        self.record()
            .ok()
            .flatten()
            .is_some_and(|record| switching(&record, now()))
    }

    /// Leaves the request for the updater, written aside then renamed, so that the updater never
    /// reads half of it.
    fn request(&self, kind: Request, id: &str) -> io::Result<()> {
        let folder = self.dir.join(REQUEST_DIR);
        let partial = folder.join(format!(".{}.part", kind.file()));
        std::fs::write(&partial, json!({ "id": id }).to_string())?;
        std::fs::rename(&partial, self.request_path(kind))
    }

    /// A commit the updater wrote to `file`, when it is one.
    fn commit(&self, file: &str) -> Option<String> {
        let commit = std::fs::read_to_string(self.dir.join(file)).ok()?;
        let commit = commit.trim();
        crate::github::is_commit(commit).then(|| commit.to_owned())
    }

    /// The commit of the running images, as the updater built them.
    pub fn built(&self) -> Option<String> {
        self.commit(BUILT_FILE)
    }

    /// The commit of the `:previous` images, which a rollback puts back; none before the first
    /// update that kept them.
    pub fn previous(&self) -> Option<String> {
        self.commit(PREVIOUS_FILE)
    }
}

/// The updater's `status.json` as [`crate::deployments`] reads it: what [`UpdateStatus`] holds
/// (the step as a word, so that a rollback's `rolling_back` reads too), and what an updater of
/// this version adds: the kind of request, the protocols of the checkout before and after,
/// whether a failed update went back by itself, and when each step started and ended. An older
/// status lacks them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct UpdaterRecord {
    /// `idle`, `running`, `done` or `failed`.
    pub state: String,
    pub id: Option<String>,
    /// `update` or `rollback`.
    pub kind: Option<String>,
    pub step: Option<String>,
    pub started_at: Option<u64>,
    pub finished_at: Option<u64>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub error: Option<String>,
    /// The `PROTOCOL_ID` of the checkout before and after the fetch (an update only).
    pub from_protocol: Option<u64>,
    pub to_protocol: Option<u64>,
    /// A failed update that had switched to the new images, and put the old ones back.
    #[serde(default)]
    pub reverted: bool,
    /// The steps, in their order; the last one has no end while it runs.
    #[serde(default)]
    pub steps: Vec<StepTime>,
}

/// When a step of the updater started and ended, Unix seconds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepTime {
    pub step: String,
    pub started_at: u64,
    #[serde(default)]
    pub finished_at: Option<u64>,
}

/// What the hub asks of the updater.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Fetch `main`, build, restart.
    Update,
    /// Put the `:previous` images back and restart.
    Rollback,
}

impl Request {
    fn file(self) -> &'static str {
        match self {
            Request::Update => REQUEST_FILE,
            Request::Rollback => ROLLBACK_FILE,
        }
    }

    /// The action of the audit log.
    pub fn action(self) -> &'static str {
        match self {
            Request::Update => "hub_update_requested",
            Request::Rollback => "hub_rollback_requested",
        }
    }
}

fn idle() -> UpdateStatus {
    UpdateStatus {
        state: UpdateState::Idle,
        id: None,
        step: None,
        started_at: None,
        finished_at: None,
        from: None,
        to: None,
        error: None,
        log: Vec::new(),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Whether `status` is that of an update under way at `now` (Unix seconds), and not of an
/// updater that died long ago.
pub fn running(status: &UpdateStatus, now: u64) -> bool {
    status.state == UpdateState::Running
        && status
            .started_at
            .is_none_or(|started| now.saturating_sub(started) < STALE_AFTER.as_secs())
}

/// The steps from which the worlds stay stopped until the updater ends: an update's
/// `saving_worlds`, and those after it; a rollback's. An updater older than this hub stopped the
/// worlds before its build: `saving_worlds` among the steps run covers that build too.
const SWITCHING_STEPS: [&str; 4] = ["saving_worlds", "restarting", "checking", "rolling_back"];

/// Whether `record` at `now` (Unix seconds) is that of an updater switching to other images: from
/// the moment it stops the worlds, or a rollback starts, to its end. A world started then would
/// run the old image under the new hub. While an update fetches and builds, the worlds start as
/// usual.
pub fn switching(record: &UpdaterRecord, now: u64) -> bool {
    let switching_step = |step: &str| SWITCHING_STEPS.contains(&step);
    record.state == "running"
        && record
            .started_at
            .is_none_or(|started| now.saturating_sub(started) < STALE_AFTER.as_secs())
        && (record.step.as_deref().is_some_and(switching_step)
            || record.steps.iter().any(|step| switching_step(&step.step)))
}

/// The refusal of a world's start while the hub updates.
pub fn updating() -> AppError {
    AppError::new(
        ErrorCode::Updating,
        "The hub is restarting on a new version. Try again in a moment.",
    )
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/v1/update", get(status).post(start))
}

pub fn updates(state: &AppState) -> Result<&Updates, AppError> {
    state
        .updates
        .as_deref()
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "This hub does not update itself."))
}

fn unreadable(path: &Path, error: io::Error) -> AppError {
    tracing::error!(path = %path.display(), %error, "cannot read or write the update folder");
    AppError::new(
        ErrorCode::Internal,
        "Something went wrong on Rustcraft's side.",
    )
}

async fn status(State(state): State<AppState>) -> Result<Json<UpdateStatus>, AppError> {
    let updates = updates(&state)?;
    updates
        .status()
        .map(Json)
        .map_err(|error| unreadable(&updates.dir, error))
}

/// Asks the machine's updater for an update, as an admin: 202 with the id the status will take.
async fn start(
    State(state): State<AppState>,
    session: Session,
) -> Result<(StatusCode, Json<StartUpdateResponse>), AppError> {
    let admin: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM account_roles WHERE account_id = $1 AND role = 'admin')",
    )
    .bind(session.account_id)
    .fetch_one(&state.db)
    .await?;
    if !admin {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "Only an admin of the hub can update it.",
        ));
    }
    let id = ask(&state, Request::Update, session.account_id, audit::SELF).await?;
    Ok((StatusCode::ACCEPTED, Json(StartUpdateResponse { id })))
}

/// Leaves `kind` for the machine's updater, as the admin `account_id` (`actor` in the audit
/// log), and gives the id its status will take. Refused while another is asked for or under
/// way, and a rollback when no previous version was kept. The caller checked the admin.
pub async fn ask(
    state: &AppState,
    kind: Request,
    account_id: uuid::Uuid,
    actor: &str,
) -> Result<String, AppError> {
    let updates = updates(state)?;
    if updates.busy() {
        return Err(AppError::new(
            ErrorCode::UpdateRunning,
            "The hub is updating already.",
        ));
    }
    let mut details = serde_json::Map::new();
    if kind == Request::Rollback {
        let Some(previous) = updates.previous() else {
            return Err(AppError::new(
                ErrorCode::InvalidRequest,
                "No previous version of the hub was kept to go back to.",
            ));
        };
        details.insert("to".into(), previous.into());
        if let Some(built) = updates.built() {
            details.insert("from".into(), built.into());
        }
    }
    let mut bytes = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut bytes);
    let id = hex::encode(bytes);
    details.insert("id".into(), id.clone().into());
    updates
        .request(kind, &id)
        .map_err(|error| unreadable(&updates.dir, error))?;
    let mut conn = state.db.acquire().await?;
    audit::record(
        &mut conn,
        actor,
        kind.action(),
        Some(account_id),
        details.into(),
    )
    .await?;
    tracing::info!(%id, account = %account_id, ?kind, "the updater was asked");
    state.notify(Topic::Update);
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: UpdateState, started_at: Option<u64>) -> UpdateStatus {
        UpdateStatus {
            state,
            started_at,
            ..idle()
        }
    }

    #[test]
    fn an_update_runs_until_it_ends_or_grows_stale() {
        let hour = 3600;
        assert!(running(
            &status(UpdateState::Running, Some(10 * hour)),
            11 * hour
        ));
        assert!(running(&status(UpdateState::Running, None), 11 * hour));
        assert!(!running(
            &status(UpdateState::Running, Some(hour)),
            11 * hour
        ));
        assert!(!running(
            &status(UpdateState::Done, Some(10 * hour)),
            11 * hour
        ));
        assert!(!running(
            &status(UpdateState::Failed, Some(10 * hour)),
            11 * hour
        ));
    }

    /// The record of an updater in `state` that ran `steps`, the last one under way.
    fn record(state: &str, steps: &[&str], started_at: u64) -> UpdaterRecord {
        UpdaterRecord {
            state: state.to_owned(),
            step: steps.last().map(|step| (*step).to_owned()),
            started_at: Some(started_at),
            steps: steps
                .iter()
                .map(|step| StepTime {
                    step: (*step).to_owned(),
                    started_at,
                    finished_at: None,
                })
                .collect(),
            ..UpdaterRecord::default()
        }
    }

    #[test]
    fn the_worlds_start_while_an_update_fetches_and_builds() {
        assert!(!switching(&record("running", &["fetching"], 100), 200));
        assert!(!switching(
            &record("running", &["fetching", "building"], 100),
            200
        ));
    }

    #[test]
    fn the_worlds_stay_stopped_from_their_stop_to_the_end_of_the_update() {
        let mut steps = vec!["fetching", "building"];
        for step in ["saving_worlds", "restarting", "checking"] {
            steps.push(step);
            assert!(switching(&record("running", &steps, 100), 200), "{step}");
        }
        assert!(!switching(&record("done", &steps, 100), 200));
        assert!(!switching(&record("failed", &steps, 100), 200));
    }

    #[test]
    fn an_older_updater_that_stops_the_worlds_first_keeps_them_stopped_while_it_builds() {
        let steps = ["fetching", "saving_worlds", "building"];
        assert!(switching(&record("running", &steps, 100), 200));
    }

    #[test]
    fn a_rollback_keeps_the_worlds_stopped() {
        assert!(switching(&record("running", &["rolling_back"], 100), 200));
        assert!(switching(
            &record("running", &["rolling_back", "checking"], 100),
            200
        ));
    }

    #[test]
    fn an_updater_that_died_long_ago_lets_the_worlds_start() {
        let stale = STALE_AFTER.as_secs() + 200;
        assert!(!switching(
            &record("running", &["fetching", "building", "saving_worlds"], 100),
            stale
        ));
    }
}
