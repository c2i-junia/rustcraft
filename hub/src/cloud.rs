//! The worlds an account keeps on the hub (`rustcraft_protocol::cloud`): their archives in
//! `--cloud-dir`, one folder per account, and a row of `cloud_worlds` each. Uploading is for
//! admins only for now; listing, downloading and deleting are for every account, its own worlds
//! only. The game calls these routes with its session (`/v1/cloud/...`), the site's account
//! page with its cookie (`crate::account_web`).
//!
//! An upload is written to a file of its own, checked, then put in place under the lock of the
//! world's row: the archive it replaces becomes the world's backup, and the backup before it is
//! dropped. A game uploads over the revision it synced last; another one is a conflict, which
//! the player settles (`force`).

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::{Path as UrlPath, Request, State},
    http::{
        header::{CONTENT_DISPOSITION, CONTENT_TYPE},
        HeaderValue, StatusCode,
    },
    response::{IntoResponse, Response},
    routing::{get, put},
    Json, Router,
};
use futures_util::StreamExt;
use rustcraft_protocol::{
    api::ErrorCode,
    cloud::{
        CloudBackup, CloudLimits, CloudUpload, CloudWorld, CloudWorldList, MAX_DEVICE_LENGTH,
        MAX_NAME_LENGTH,
    },
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use tokio::io::AsyncWriteExt;
use tower::ServiceExt;
use tower_http::services::ServeFile;
use uuid::Uuid;

use crate::{
    admin_web::ApiQuery,
    error::AppError,
    sessions::{GameVersion, Session},
    AppState,
};

/// The largest archive of a world, by default.
pub const MAX_WORLD_BYTES: u64 = 256 * 1024 * 1024;
/// The most worlds of an account, by default.
pub const MAX_WORLDS: u32 = 20;
/// The most bytes of an account's archives, backups included, by default.
pub const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// The uploads an account makes per [`UPLOAD_WINDOW`], by default.
pub const UPLOADS: usize = 30;
pub const UPLOAD_WINDOW: Duration = Duration::from_secs(60 * 60);

/// The first bytes of a gzip stream: an archive of the game is one.
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

/// The limits of the accounts' clouds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_world_bytes: u64,
    pub max_worlds: u32,
    pub max_total_bytes: u64,
    /// Uploads per account per `window`.
    pub uploads: usize,
    pub window: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_world_bytes: MAX_WORLD_BYTES,
            max_worlds: MAX_WORLDS,
            max_total_bytes: MAX_TOTAL_BYTES,
            uploads: UPLOADS,
            window: UPLOAD_WINDOW,
        }
    }
}

/// The cloud's share of the hub's state.
#[derive(Default)]
pub struct Cloud {
    /// Where the archives are kept (`--cloud-dir`); without it, the hub keeps no world.
    pub dir: Option<PathBuf>,
    limits: Mutex<Limits>,
    /// The recent uploads of each account.
    uploads: Mutex<HashMap<Uuid, VecDeque<Instant>>>,
    /// The accounts uploading now: one upload at a time each.
    in_flight: Mutex<HashSet<Uuid>>,
}

impl Cloud {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            ..Default::default()
        }
    }

    pub fn limits(&self) -> Limits {
        *self.limits.lock().unwrap()
    }

    /// Changes the limits: for the tests, and an operator's flags.
    pub fn set_limits(&self, limits: Limits) {
        *self.limits.lock().unwrap() = limits;
    }

    fn dir(&self) -> Result<&Path, AppError> {
        self.dir.as_deref().ok_or_else(|| {
            let mut error = AppError::new(ErrorCode::Forbidden, "This hub keeps no worlds.");
            error.status = Some(StatusCode::SERVICE_UNAVAILABLE);
            error
        })
    }

    /// Counts an upload of `account` at `now`, or refuses it past the limit.
    fn count_upload(&self, account: Uuid, now: Instant) -> Result<(), AppError> {
        let limits = self.limits();
        let mut uploads = self.uploads.lock().unwrap();
        uploads.retain(|_, hits| {
            hits.back()
                .is_some_and(|&t| now.saturating_duration_since(t) < limits.window)
        });
        let hits = uploads.entry(account).or_default();
        while hits
            .front()
            .is_some_and(|&t| now.saturating_duration_since(t) >= limits.window)
        {
            hits.pop_front();
        }
        if hits.len() >= limits.uploads {
            let wait =
                (hits[hits.len() - limits.uploads] + limits.window).saturating_duration_since(now);
            return Err(AppError::new(
                ErrorCode::RateLimited,
                "You uploaded many worlds in a short time. Try again later.",
            )
            .retry_after(wait.as_secs().max(1)));
        }
        hits.push_back(now);
        Ok(())
    }

    fn enter(&self, account: Uuid) -> Result<UploadSlot<'_>, AppError> {
        if !self.in_flight.lock().unwrap().insert(account) {
            return Err(AppError::new(
                ErrorCode::RateLimited,
                "Another upload of this account is under way.",
            )
            .retry_after(5));
        }
        Ok(UploadSlot {
            cloud: self,
            account,
        })
    }
}

/// The upload an account is making; dropping it frees the account.
struct UploadSlot<'a> {
    cloud: &'a Cloud,
    account: Uuid,
}

impl Drop for UploadSlot<'_> {
    fn drop(&mut self) {
        self.cloud.in_flight.lock().unwrap().remove(&self.account);
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/cloud/worlds", get(list_route))
        .route("/v1/cloud/worlds/{id}", put(upload).delete(delete_route))
        .route("/v1/cloud/worlds/{id}/archive", get(download_route))
}

fn no_such_world() -> AppError {
    AppError::new(ErrorCode::NotFound, "There is no such world in the cloud.")
}

fn world_id(text: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(text).map_err(|_| no_such_world())
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::InvalidRequest, message)
}

/// The refusal of an upload by an account that is not an admin.
pub fn uploads_are_for_admins() -> AppError {
    AppError::new(
        ErrorCode::Forbidden,
        "Only admins can keep worlds in the cloud for now.",
    )
}

/// The archive of `world` of `account`, or its backup.
fn archive_path(dir: &Path, account: Uuid, world: Uuid, backup: bool) -> PathBuf {
    let suffix = if backup { ".backup" } else { "" };
    dir.join(account.to_string())
        .join(format!("{world}{suffix}.rcw"))
}

#[derive(sqlx::FromRow)]
struct Row {
    world_id: Uuid,
    name: String,
    size: i64,
    fingerprint: String,
    revision: i64,
    game_version: Option<String>,
    device: Option<String>,
    uploaded_at: OffsetDateTime,
    backup_size: Option<i64>,
    backup_revision: Option<i64>,
    backup_at: Option<OffsetDateTime>,
}

const COLUMNS: &str = "world_id, name, size, fingerprint, revision, game_version, device, \
     uploaded_at, backup_size, backup_revision, backup_at";

fn unsigned(value: i64) -> u64 {
    value.try_into().unwrap_or(0)
}

fn unix(at: OffsetDateTime) -> u64 {
    unsigned(at.unix_timestamp())
}

impl From<Row> for CloudWorld {
    fn from(row: Row) -> Self {
        let backup = match (row.backup_size, row.backup_revision, row.backup_at) {
            (Some(size), Some(revision), Some(at)) => Some(CloudBackup {
                size: unsigned(size),
                revision: unsigned(revision),
                uploaded_at: unix(at),
            }),
            _ => None,
        };
        CloudWorld {
            id: row.world_id,
            name: row.name,
            size: unsigned(row.size),
            fingerprint: row.fingerprint,
            revision: unsigned(row.revision),
            game_version: row.game_version,
            device: row.device,
            uploaded_at: unix(row.uploaded_at),
            backup,
        }
    }
}

/// Whether `account` holds the `admin` role.
pub(crate) async fn is_admin(db: &PgPool, account: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM account_roles WHERE account_id = $1 AND role = 'admin')",
    )
    .bind(account)
    .fetch_one(db)
    .await
}

/// The worlds of `account`, last uploaded first, and what it may still keep.
pub(crate) async fn list(state: &AppState, account: Uuid) -> Result<CloudWorldList, AppError> {
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM cloud_worlds WHERE account_id = $1 \
         ORDER BY uploaded_at DESC, world_id"
    ))
    .bind(account)
    .fetch_all(&state.db)
    .await?;
    let limits = state.cloud.limits();
    let used = rows
        .iter()
        .map(|row| unsigned(row.size) + row.backup_size.map_or(0, unsigned))
        .sum();
    Ok(CloudWorldList {
        worlds: rows.into_iter().map(CloudWorld::from).collect(),
        can_upload: state.cloud.dir.is_some() && is_admin(&state.db, account).await?,
        limits: CloudLimits {
            max_world_bytes: limits.max_world_bytes,
            max_worlds: limits.max_worlds,
            max_total_bytes: limits.max_total_bytes,
            used_bytes: used,
        },
    })
}

/// The archive of `world` of `account`, or its backup, as a download.
pub(crate) async fn download(
    state: &AppState,
    account: Uuid,
    world: Uuid,
    backup: bool,
    request: Request,
) -> Result<Response, AppError> {
    let dir = state.cloud.dir()?;
    let row: Option<(String, Option<i64>)> = sqlx::query_as(
        "SELECT name, backup_size FROM cloud_worlds WHERE account_id = $1 AND world_id = $2",
    )
    .bind(account)
    .bind(world)
    .fetch_optional(&state.db)
    .await?;
    let Some((name, backup_size)) = row else {
        return Err(no_such_world());
    };
    if backup && backup_size.is_none() {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "This world has no backup.",
        ));
    }
    let path = archive_path(dir, account, world, backup);
    let mut response = ServeFile::new(path)
        .oneshot(request)
        .await
        .map_err(|_| no_such_world())?
        .map(Body::new);
    if response.status() == StatusCode::NOT_FOUND {
        tracing::error!(%account, %world, backup, "the archive of a world in the cloud is missing");
        return Err(no_such_world());
    }
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    // the name as the file a browser saves: what is not plain ASCII becomes `_`
    let file: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    if let Ok(value) = HeaderValue::try_from(format!("attachment; filename=\"{file}.rcw\"")) {
        headers.insert(CONTENT_DISPOSITION, value);
    }
    Ok(response.into_response())
}

/// Deletes `world` of `account`, its archive and its backup.
pub(crate) async fn delete(state: &AppState, account: Uuid, world: Uuid) -> Result<(), AppError> {
    let dir = state.cloud.dir()?.to_owned();
    let mut tx = state.db.begin().await?;
    let deleted = sqlx::query("DELETE FROM cloud_worlds WHERE account_id = $1 AND world_id = $2")
        .bind(account)
        .bind(world)
        .execute(&mut *tx)
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(no_such_world());
    }
    tx.commit().await?;
    for backup in [false, true] {
        remove_file(&archive_path(&dir, account, world, backup)).await;
    }
    Ok(())
}

/// Forgets every world of `account`, in `tx`, and returns the folder of their archives, to be
/// removed once `tx` is committed ([`remove_account_files`]).
pub async fn erase_account(
    tx: &mut PgConnection,
    dir: Option<&Path>,
    account: Uuid,
) -> Result<Option<PathBuf>, sqlx::Error> {
    sqlx::query("DELETE FROM cloud_worlds WHERE account_id = $1")
        .bind(account)
        .execute(tx)
        .await?;
    Ok(dir.map(|dir| dir.join(account.to_string())))
}

/// Removes the folder [`erase_account`] returned.
pub async fn remove_account_files(folder: Option<PathBuf>) {
    if let Some(folder) = folder {
        if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(%error, folder = %folder.display(), "cannot remove the worlds of a deleted account");
            }
        }
    }
}

async fn remove_file(path: &Path) {
    if let Err(error) = tokio::fs::remove_file(path).await {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(%error, path = %path.display(), "cannot remove an archive of the cloud");
        }
    }
}

async fn list_route(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<CloudWorldList>, AppError> {
    Ok(Json(list(&state, session.account_id).await?))
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ArchiveQuery {
    #[serde(default)]
    pub backup: bool,
}

async fn download_route(
    State(state): State<AppState>,
    session: Session,
    UrlPath(id): UrlPath<String>,
    ApiQuery(query): ApiQuery<ArchiveQuery>,
    request: Request,
) -> Result<Response, AppError> {
    download(
        &state,
        session.account_id,
        world_id(&id)?,
        query.backup,
        request,
    )
    .await
}

async fn delete_route(
    State(state): State<AppState>,
    session: Session,
    UrlPath(id): UrlPath<String>,
) -> Result<StatusCode, AppError> {
    delete(&state, session.account_id, world_id(&id)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A name or a device name: trimmed, `1..=max` characters, none of them a control character.
fn check_text(text: &str, max: usize, what: &str) -> Result<String, AppError> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > max || text.chars().any(char::is_control) {
        return Err(invalid(format!(
            "A {what} has 1 to {max} characters, none of them a control character."
        )));
    }
    Ok(text.to_owned())
}

/// The refusal of an upload over another revision than the one the hub keeps.
fn conflict(kept: i64) -> AppError {
    AppError::new(
        ErrorCode::CloudConflict,
        format!("This world changed in the cloud since it was synced (revision {kept} there)."),
    )
}

/// Whether an upload over `base` (and `force`) may replace the revision `kept` (none for a world
/// the hub does not keep).
pub fn upload_allowed(kept: Option<i64>, base: Option<u64>, force: bool) -> bool {
    force || kept.map(unsigned) == base
}

/// The bytes the account's archives would take once `world` holds `new` bytes and its backup the
/// archive it holds now: `others` for the other worlds, and the archive now, if any.
pub fn total_after_upload(others: u64, current: Option<u64>, new: u64) -> u64 {
    others + current.unwrap_or(0) + new
}

/// `PUT /v1/cloud/worlds/{id}?name=…&base=…`, the archive as the body.
async fn upload(
    State(state): State<AppState>,
    session: Session,
    UrlPath(id): UrlPath<String>,
    ApiQuery(query): ApiQuery<CloudUpload>,
    request: Request,
) -> Result<(StatusCode, Json<CloudWorld>), AppError> {
    let world = world_id(&id)?;
    let account = session.account_id;
    let dir = state.cloud.dir()?.to_owned();
    if !is_admin(&state.db, account).await? {
        return Err(uploads_are_for_admins());
    }
    let name = check_text(&query.name, MAX_NAME_LENGTH, "world name")?;
    let device = query
        .device
        .as_deref()
        .map(|device| check_text(device, MAX_DEVICE_LENGTH, "device name"))
        .transpose()?;
    let game = GameVersion::from_headers(request.headers()).map(|game| match game.commit {
        Some(commit) => format!("{}/{commit}", game.protocol),
        None => game.protocol.to_string(),
    });
    let limits = state.cloud.limits();
    let _slot = state.cloud.enter(account)?;
    state.cloud.count_upload(account, Instant::now())?;

    // Refused before the body is read, when it can be: then checked again under the lock.
    let kept: Option<i64> = sqlx::query_scalar(
        "SELECT revision FROM cloud_worlds WHERE account_id = $1 AND world_id = $2",
    )
    .bind(account)
    .bind(world)
    .fetch_optional(&state.db)
    .await?;
    if !upload_allowed(kept, query.base, query.force) {
        return Err(conflict(kept.unwrap_or(0)));
    }
    if kept.is_none() {
        check_count(&state.db, account, world, limits).await?;
    }

    let folder = dir.join(account.to_string());
    tokio::fs::create_dir_all(&folder).await.map_err(internal)?;
    let temporary = folder.join(format!(".{world}.{}.tmp", Uuid::new_v4().simple()));
    let received = receive(request.into_body(), &temporary, limits.max_world_bytes).await;
    let (size, fingerprint) = match received {
        Ok(received) => received,
        Err(error) => {
            remove_file(&temporary).await;
            return Err(error);
        }
    };
    let placed = place(
        &state,
        &dir,
        account,
        world,
        &temporary,
        &name,
        device,
        game,
        size,
        fingerprint,
        &query,
    )
    .await;
    remove_file(&temporary).await;
    placed
}

/// Refuses a new world past the most worlds of an account.
async fn check_count(
    db: &PgPool,
    account: Uuid,
    world: Uuid,
    limits: Limits,
) -> Result<(), AppError> {
    let others: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM cloud_worlds WHERE account_id = $1 AND world_id <> $2",
    )
    .bind(account)
    .bind(world)
    .fetch_one(db)
    .await?;
    if unsigned(others) >= u64::from(limits.max_worlds) {
        return Err(AppError::new(
            ErrorCode::QuotaReached,
            format!(
                "The cloud keeps {} worlds at most. Delete one first.",
                limits.max_worlds
            ),
        ));
    }
    Ok(())
}

fn internal(error: std::io::Error) -> AppError {
    tracing::error!(%error, "writing a world of the cloud failed");
    AppError::new(
        ErrorCode::Internal,
        "Something went wrong on Rustcraft's side.",
    )
}

/// Writes `body` to `path`, at most `max` bytes, and returns its size and SHA-256. Refuses what
/// is not a gzip stream.
async fn receive(body: Body, path: &Path, max: u64) -> Result<(u64, String), AppError> {
    let too_large = || {
        AppError::too_large(format!(
            "A world in the cloud is {} MiB at most.",
            max / (1024 * 1024)
        ))
    };
    let mut file = tokio::fs::File::create(path).await.map_err(internal)?;
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    let mut head = Vec::with_capacity(GZIP_MAGIC.len());
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| invalid("The upload was cut short."))?;
        size += chunk.len() as u64;
        if size > max {
            return Err(too_large());
        }
        if head.len() < GZIP_MAGIC.len() {
            let take = (GZIP_MAGIC.len() - head.len()).min(chunk.len());
            head.extend_from_slice(&chunk[..take]);
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(internal)?;
    }
    if head != GZIP_MAGIC {
        return Err(invalid("This is not an archive of a world."));
    }
    file.sync_all().await.map_err(internal)?;
    Ok((size, hex::encode(hasher.finalize())))
}

/// Puts the archive at `temporary` in place of the world's, under the lock of its row, the
/// archive before it becoming its backup.
#[allow(clippy::too_many_arguments)]
async fn place(
    state: &AppState,
    dir: &Path,
    account: Uuid,
    world: Uuid,
    temporary: &Path,
    name: &str,
    device: Option<String>,
    game: Option<String>,
    size: u64,
    fingerprint: String,
    query: &CloudUpload,
) -> Result<(StatusCode, Json<CloudWorld>), AppError> {
    let limits = state.cloud.limits();
    let mut tx = state.db.begin().await?;
    // the account's rows, locked: two uploads of the account never pass the quotas together
    let rows: Vec<(Uuid, i64, Option<i64>, i64, String)> = sqlx::query_as(
        "SELECT world_id, size, backup_size, revision, fingerprint FROM cloud_worlds \
         WHERE account_id = $1 FOR UPDATE",
    )
    .bind(account)
    .fetch_all(&mut *tx)
    .await?;
    let current = rows.iter().find(|row| row.0 == world);
    if !upload_allowed(current.map(|row| row.3), query.base, query.force) {
        return Err(conflict(current.map_or(0, |row| row.3)));
    }
    if current.is_none() && rows.len() as u64 >= u64::from(limits.max_worlds) {
        return Err(AppError::new(
            ErrorCode::QuotaReached,
            format!(
                "The cloud keeps {} worlds at most. Delete one first.",
                limits.max_worlds
            ),
        ));
    }
    // the same archive again: nothing to keep, and the backup stays
    if let Some(row) = current.filter(|row| row.4 == fingerprint) {
        let kept: Row = sqlx::query_as(&format!(
            "SELECT {COLUMNS} FROM cloud_worlds WHERE account_id = $1 AND world_id = $2"
        ))
        .bind(account)
        .bind(row.0)
        .fetch_one(&mut *tx)
        .await?;
        return Ok((StatusCode::OK, Json(kept.into())));
    }
    let others: u64 = rows
        .iter()
        .filter(|row| row.0 != world)
        .map(|row| unsigned(row.1) + row.2.map_or(0, unsigned))
        .sum();
    let total = total_after_upload(others, current.map(|row| unsigned(row.1)), size);
    if total > limits.max_total_bytes {
        return Err(AppError::new(
            ErrorCode::QuotaReached,
            format!(
                "The cloud keeps {} MiB at most, backups included. Delete a world first.",
                limits.max_total_bytes / (1024 * 1024)
            ),
        ));
    }
    let path = archive_path(dir, account, world, false);
    let backup = archive_path(dir, account, world, true);
    if current.is_some() {
        tokio::fs::rename(&path, &backup).await.map_err(internal)?;
    }
    tokio::fs::rename(temporary, &path)
        .await
        .map_err(internal)?;
    let size = i64::try_from(size).unwrap_or(i64::MAX);
    let row: Row = sqlx::query_as(&format!(
        "INSERT INTO cloud_worlds (account_id, world_id, name, size, fingerprint, revision, \
             game_version, device) \
         VALUES ($1, $2, $3, $4, $5, 1, $6, $7) \
         ON CONFLICT (account_id, world_id) DO UPDATE SET \
             backup_size = cloud_worlds.size, backup_revision = cloud_worlds.revision, \
             backup_at = cloud_worlds.uploaded_at, name = EXCLUDED.name, size = EXCLUDED.size, \
             fingerprint = EXCLUDED.fingerprint, revision = cloud_worlds.revision + 1, \
             game_version = EXCLUDED.game_version, device = EXCLUDED.device, uploaded_at = now() \
         RETURNING {COLUMNS}"
    ))
    .bind(account)
    .bind(world)
    .bind(name)
    .bind(size)
    .bind(&fingerprint)
    .bind(game)
    .bind(device)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    let status = if current.is_some() {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((status, Json(row.into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_replaces_only_the_revision_it_was_made_over() {
        // a new world: only an upload that knows none
        assert!(upload_allowed(None, None, false));
        assert!(!upload_allowed(None, Some(1), false));
        // a kept world: only over its revision
        assert!(upload_allowed(Some(3), Some(3), false));
        assert!(!upload_allowed(Some(3), Some(2), false));
        assert!(!upload_allowed(Some(3), None, false));
        // the player chose this copy
        assert!(upload_allowed(Some(3), Some(2), true));
        assert!(upload_allowed(Some(3), None, true));
    }

    #[test]
    fn the_archive_replaced_counts_as_the_backup() {
        let first = total_after_upload(100, None, 10);
        let again = total_after_upload(100, Some(10), 10);
        assert!(again > first, "the backup takes room too");
    }

    #[test]
    fn uploads_past_the_limit_wait() {
        let cloud = Cloud::new(None);
        cloud.set_limits(Limits {
            uploads: 2,
            ..Limits::default()
        });
        let account = Uuid::new_v4();
        let now = Instant::now();
        cloud.count_upload(account, now).unwrap();
        cloud.count_upload(account, now).unwrap();
        let refused = cloud.count_upload(account, now).unwrap_err();
        assert_eq!(refused.code, ErrorCode::RateLimited);
        // another account is not held back
        cloud.count_upload(Uuid::new_v4(), now).unwrap();
        // once the window passed
        let later = now + cloud.limits().window;
        cloud.count_upload(account, later).unwrap();
    }

    #[test]
    fn one_upload_at_a_time_per_account() {
        let cloud = Cloud::new(None);
        let account = Uuid::new_v4();
        let slot = cloud.enter(account).unwrap();
        assert!(cloud.enter(account).is_err());
        assert!(cloud.enter(Uuid::new_v4()).is_ok());
        drop(slot);
        assert!(cloud.enter(account).is_ok());
    }
}
