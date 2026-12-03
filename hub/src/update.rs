//! Updates of the hub by its admins. The hub cannot update itself: it runs in a container that
//! sees neither Docker nor the checkout. An admin asks (`POST /v1/update`), the hub leaves a
//! request file in `request/` of the update folder (`--update-dir`), and the updater of the
//! machine (`deploy/rustcraft-update.sh`, which systemd starts when the file appears) fetches,
//! builds and restarts, writing its progress to `status.json` there. `GET /v1/update` serves
//! that file, as the reverse proxy does while the hub restarts.

use std::{
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use rand::RngCore;
use rustcraft_protocol::api::{ErrorCode, StartUpdateResponse, UpdateState, UpdateStatus};
use serde_json::json;

use crate::{audit, error::AppError, live::Topic, sessions::Session, AppState};

/// The file the updater writes its progress to, in the update folder.
pub const STATUS_FILE: &str = "status.json";
/// The folder of the requests, the only one the hub writes to, and the request in it.
pub const REQUEST_DIR: &str = "request";
pub const REQUEST_FILE: &str = "update";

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

    fn request_path(&self) -> PathBuf {
        self.dir.join(REQUEST_DIR).join(REQUEST_FILE)
    }

    /// Whether an update is asked for or under way: then the hosted worlds do not start.
    pub fn busy(&self) -> bool {
        self.request_path().exists() || self.status().is_ok_and(|status| running(&status, now()))
    }

    /// Leaves the request for the updater, written aside then renamed, so that the updater never
    /// reads half of it.
    fn request(&self, id: &str) -> io::Result<()> {
        let folder = self.dir.join(REQUEST_DIR);
        let partial = folder.join(format!(".{REQUEST_FILE}.part"));
        std::fs::write(&partial, json!({ "id": id }).to_string())?;
        std::fs::rename(&partial, self.request_path())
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

/// The refusal of a world's start while the hub updates.
pub fn updating() -> AppError {
    AppError::new(
        ErrorCode::Updating,
        "The hub is updating. Try again in a few minutes.",
    )
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/v1/update", get(status).post(start))
}

fn updates(state: &AppState) -> Result<&Updates, AppError> {
    state
        .updates
        .as_deref()
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "This hub does not update itself."))
}

fn unreadable(path: &Path, error: io::Error) -> AppError {
    tracing::error!(path = %path.display(), %error, "cannot read or write the update folder");
    AppError::new(ErrorCode::Internal, "Something went wrong on the hub.")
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
    let updates = updates(&state)?;
    if updates.busy() {
        return Err(AppError::new(
            ErrorCode::UpdateRunning,
            "The hub is updating already.",
        ));
    }
    let mut bytes = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut bytes);
    let id = hex::encode(bytes);
    updates
        .request(&id)
        .map_err(|error| unreadable(&updates.dir, error))?;
    let mut conn = state.db.acquire().await?;
    audit::record(
        &mut conn,
        audit::SELF,
        "hub_update_requested",
        Some(session.account_id),
        json!({ "id": id }),
    )
    .await?;
    tracing::info!(%id, account = %session.account_id, "an update of the hub was asked for");
    state.notify(Topic::Update);
    Ok((StatusCode::ACCEPTED, Json(StartUpdateResponse { id })))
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
}
