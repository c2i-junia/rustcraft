//! The probe's HTTP API, on its Unix socket. GETs only, and nothing in them changes anything:
//!
//! - `GET /v1/overview`: the machine, the containers of the project, the sites and the backups;
//! - `GET /v1/host`: the machine only, which `/proc` gives at once (the hub reads it every
//!   minute);
//! - `GET /v1/volumes`: the volumes of the project and their size;
//! - `GET /v1/logs/{container}?tail=200&level=warn&q=text`: the last lines of a container of the
//!   project, filtered by level or text.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    extract::{rejection::QueryRejection, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Mutex;

use crate::{
    backups::{self, Backup},
    docker::{self, Container, Docker, LogLine, Volume},
    host::{self, Host},
    sites::{Site, Sites},
};

/// How long an overview is kept: the Pulse of several admins asks for it at once.
const OVERVIEW_FOR: Duration = Duration::from_secs(10);
/// How long the sizes of the volumes are kept: Docker measures every volume of the machine.
const VOLUMES_FOR: Duration = Duration::from_secs(10 * 60);

/// The lines of a log by default, and the most.
pub const DEFAULT_TAIL: u32 = 200;
pub const MAX_TAIL: u32 = 2000;
/// The lines read to filter: the last `tail` that match are among them.
pub const FILTERED_READ: u32 = 5000;
/// The longest text filter, in `char`s.
pub const QUERY_LENGTH: usize = 100;

/// What the probe reads, and what it keeps of it.
pub struct Probe {
    pub docker: Docker,
    pub sites: Sites,
    pub backups: PathBuf,
    pub disk: PathBuf,
    overview: Mutex<Option<(Instant, Overview)>>,
    volumes: Mutex<Option<(Instant, Volumes)>>,
}

impl Probe {
    pub fn new(docker: Docker, sites: Sites, backups: PathBuf, disk: PathBuf) -> Self {
        Self {
            docker,
            sites,
            backups,
            disk,
            overview: Mutex::new(None),
            volumes: Mutex::new(None),
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

pub fn router(probe: Arc<Probe>) -> Router {
    Router::new()
        .route("/v1/overview", get(overview))
        .route("/v1/host", get(host))
        .route("/v1/volumes", get(volumes))
        .route("/v1/logs/{container}", get(logs))
        .fallback(|| async { refuse(StatusCode::NOT_FOUND, "There is no such endpoint.") })
        .with_state(probe)
}

fn refuse(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

#[derive(Clone, Debug, Serialize)]
pub struct Backups {
    pub dir: String,
    pub files: Vec<Backup>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Overview {
    /// Unix seconds, when it was read.
    pub at: u64,
    pub version: &'static str,
    pub host: Host,
    pub containers: Vec<Container>,
    /// Why there are no containers: Docker did not answer.
    pub docker_error: Option<String>,
    pub sites: Vec<Site>,
    pub backups: Backups,
}

async fn overview(State(probe): State<Arc<Probe>>) -> Json<Overview> {
    let mut kept = probe.overview.lock().await;
    if let Some((at, overview)) = &*kept {
        if at.elapsed() < OVERVIEW_FOR {
            return Json(overview.clone());
        }
    }
    let (containers, docker_error) = match probe.docker.containers().await {
        Ok(containers) => (containers, None),
        Err(error) => {
            tracing::warn!(%error, "cannot list the containers");
            (Vec::new(), Some(error.to_string()))
        }
    };
    let backups = match backups::list(&probe.backups) {
        Ok(files) => Backups {
            dir: probe.backups.display().to_string(),
            files,
            error: None,
        },
        Err(error) => Backups {
            dir: probe.backups.display().to_string(),
            files: Vec::new(),
            error: Some(error.to_string()),
        },
    };
    let overview = Overview {
        at: now(),
        version: env!("CARGO_PKG_VERSION"),
        host: host::read(&probe.disk),
        containers,
        docker_error,
        sites: probe.sites.last(),
        backups,
    };
    *kept = Some((Instant::now(), overview.clone()));
    Json(overview)
}

#[derive(Clone, Debug, Serialize)]
pub struct HostNow {
    /// Unix seconds, when it was read.
    pub at: u64,
    pub host: Host,
}

async fn host(State(probe): State<Arc<Probe>>) -> Json<HostNow> {
    Json(HostNow {
        at: now(),
        host: host::read(&probe.disk),
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct Volumes {
    pub at: u64,
    pub volumes: Vec<Volume>,
}

async fn volumes(State(probe): State<Arc<Probe>>) -> Response {
    let mut kept = probe.volumes.lock().await;
    if let Some((at, volumes)) = &*kept {
        if at.elapsed() < VOLUMES_FOR {
            return Json(volumes.clone()).into_response();
        }
    }
    match probe.docker.volumes().await {
        Ok(volumes) => {
            let volumes = Volumes { at: now(), volumes };
            *kept = Some((Instant::now(), volumes.clone()));
            Json(volumes).into_response()
        }
        Err(error) => {
            tracing::warn!(%error, "cannot measure the volumes");
            refuse(
                StatusCode::BAD_GATEWAY,
                "Docker did not measure the volumes.",
            )
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogsQuery {
    pub tail: Option<u32>,
    /// `error`, `warn`, `info` or `debug`: the lines of that level or graver.
    pub level: Option<String>,
    /// Lines that hold this text, whatever its case.
    pub q: Option<String>,
}

/// How grave a line is, the gravest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

impl Level {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "error" => Some(Level::Error),
            "warn" => Some(Level::Warn),
            "info" => Some(Level::Info),
            "debug" => Some(Level::Debug),
            _ => None,
        }
    }

    /// The level a line says, by the first word in capitals that names one: tracing's `WARN`,
    /// Postgres's `WARNING:` or `LOG:`.
    pub fn of(text: &str) -> Option<Self> {
        text.split(|c: char| !c.is_ascii_alphabetic())
            .find_map(|word| match word {
                "ERROR" | "FATAL" | "PANIC" | "CRITICAL" => Some(Level::Error),
                "WARN" | "WARNING" => Some(Level::Warn),
                "INFO" | "LOG" | "NOTICE" => Some(Level::Info),
                "DEBUG" | "TRACE" => Some(Level::Debug),
                _ => None,
            })
    }
}

/// A filter of lines, from a query that was checked.
#[derive(Debug, PartialEq, Eq)]
pub struct Filter {
    pub tail: u32,
    pub level: Option<Level>,
    /// Lowercase.
    pub text: Option<String>,
}

impl Filter {
    pub fn from_query(query: LogsQuery) -> Result<Self, &'static str> {
        let tail = query.tail.unwrap_or(DEFAULT_TAIL).clamp(1, MAX_TAIL);
        let level = match query.level.as_deref().filter(|level| !level.is_empty()) {
            None => None,
            Some(name) => {
                Some(Level::parse(name).ok_or("The level is error, warn, info or debug.")?)
            }
        };
        let text = query
            .q
            .map(|q| q.trim().to_lowercase())
            .filter(|q| !q.is_empty());
        if text
            .as_ref()
            .is_some_and(|text| text.chars().count() > QUERY_LENGTH)
        {
            return Err("The text filter is 100 characters at most.");
        }
        Ok(Self { tail, level, text })
    }

    /// The lines asked of Docker: the tail, or more when some will be filtered out.
    pub fn read(&self) -> u32 {
        if self.level.is_some() || self.text.is_some() {
            FILTERED_READ
        } else {
            self.tail
        }
    }

    pub fn keeps(&self, line: &LogLine) -> bool {
        self.level
            .is_none_or(|most| Level::of(&line.text).is_some_and(|level| level <= most))
            && self
                .text
                .as_ref()
                .is_none_or(|text| line.text.to_lowercase().contains(text))
    }

    /// The last `tail` lines of `lines` it keeps.
    pub fn apply(&self, lines: Vec<LogLine>) -> Vec<LogLine> {
        let mut kept: Vec<LogLine> = lines.into_iter().filter(|line| self.keeps(line)).collect();
        let extra = kept.len().saturating_sub(self.tail as usize);
        kept.drain(..extra);
        kept
    }
}

#[derive(Debug, Serialize)]
struct Logs {
    container: String,
    /// The lines read of the log, before the filter.
    scanned: usize,
    lines: Vec<LogLine>,
}

async fn logs(
    State(probe): State<Arc<Probe>>,
    Path(container): Path<String>,
    query: Result<Query<LogsQuery>, QueryRejection>,
) -> Response {
    let filter = match query
        .map_err(|_| "The query does not parse.")
        .and_then(|Query(query)| Filter::from_query(query))
    {
        Ok(filter) => filter,
        Err(message) => return refuse(StatusCode::BAD_REQUEST, message),
    };
    let unknown = || {
        refuse(
            StatusCode::NOT_FOUND,
            "There is no such container of the project.",
        )
    };
    if !docker::is_project_container(&container) {
        return unknown();
    }
    // only a container Docker lists among those of the project
    match probe.docker.containers().await {
        Ok(containers) if containers.iter().any(|c| c.name == container) => {}
        Ok(_) => return unknown(),
        Err(error) => {
            tracing::warn!(%error, "cannot list the containers");
            return refuse(StatusCode::BAD_GATEWAY, "Docker did not answer.");
        }
    }
    match probe.docker.logs(&container, filter.read()).await {
        Ok(lines) => {
            let scanned = lines.len();
            Json(Logs {
                container,
                scanned,
                lines: filter.apply(lines),
            })
            .into_response()
        }
        Err(error) => {
            tracing::warn!(%error, container, "cannot read a log");
            refuse(StatusCode::BAD_GATEWAY, "Docker did not give the log.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> LogLine {
        LogLine {
            at: String::new(),
            stream: "out",
            text: text.to_owned(),
        }
    }

    fn filter(
        tail: Option<u32>,
        level: Option<&str>,
        q: Option<&str>,
    ) -> Result<Filter, &'static str> {
        Filter::from_query(LogsQuery {
            tail,
            level: level.map(Into::into),
            q: q.map(Into::into),
        })
    }

    #[test]
    fn the_tail_is_bounded() {
        assert_eq!(filter(None, None, None).unwrap().tail, DEFAULT_TAIL);
        assert_eq!(filter(Some(0), None, None).unwrap().tail, 1);
        assert_eq!(filter(Some(50), None, None).unwrap().tail, 50);
        assert_eq!(filter(Some(1_000_000), None, None).unwrap().tail, MAX_TAIL);
        // what is read: the tail alone, or enough to filter
        assert_eq!(filter(Some(50), None, None).unwrap().read(), 50);
        assert_eq!(
            filter(Some(50), Some("warn"), None).unwrap().read(),
            FILTERED_READ
        );
    }

    #[test]
    fn a_bad_filter_is_refused() {
        assert!(filter(None, Some("loud"), None).is_err());
        assert!(filter(None, None, Some(&"x".repeat(101))).is_err());
        assert_eq!(filter(None, Some(""), Some("  ")).unwrap().level, None);
        assert_eq!(filter(None, Some(""), Some("  ")).unwrap().text, None);
    }

    #[test]
    fn lines_are_filtered_by_level_and_text_then_tailed() {
        let lines = vec![
            line("2026-12-03 INFO rustcraft_hub: the hub is up"),
            line("WARN rustcraft_hub::realms: a world did not stop"),
            line("ERROR:  duplicate key value"),
            line("LOG:  checkpoint complete"),
            line("plain text with error in it"),
            line("ERROR rustcraft_hub: the agent did not answer"),
        ];
        let warn = filter(None, Some("warn"), None)
            .unwrap()
            .apply(lines.clone());
        assert_eq!(warn.len(), 3);
        let errors = filter(Some(1), Some("error"), None)
            .unwrap()
            .apply(lines.clone());
        assert_eq!(errors.len(), 1);
        assert!(errors[0].text.contains("agent"));
        let text = filter(None, None, Some("ERROR IN"))
            .unwrap()
            .apply(lines.clone());
        assert_eq!(text.len(), 1);
        let all = filter(Some(2), None, None).unwrap().apply(lines);
        assert_eq!(all.len(), 2);
        assert!(all[1].text.contains("agent"));
    }
}
