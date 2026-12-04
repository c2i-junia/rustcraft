//! The hub's side of `rustcraft-probe` (`hub/probe`): the service of the machine that tells,
//! read only, its containers and their logs, its disk, memory and load, the sites and the
//! backups. It serves them on a Unix socket that the hub's container mounts (`--probe-socket`).
//! Without the socket, the probe is not installed, and the web admin says so: nothing of the
//! hub needs it.

use std::{io, path::PathBuf, time::Duration};

use serde::Deserialize;
use serde_json::Value;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};

/// How long the probe may take: Docker answers within its own 10 s.
const TIMEOUT: Duration = Duration::from_secs(15);
/// The most an answer of the probe may hold: a log of 2000 lines of 4 kB, and its JSON.
const LIMIT: usize = 12 * 1024 * 1024;

/// Why the probe told nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum ProbeError {
    /// No `--probe-socket`, or no socket there: it is not installed.
    NotInstalled,
    /// It refused, with its status and message (an unknown container: 404).
    Refused(u16, String),
    /// It did not answer, or not well.
    Failed(String),
}

/// The probe of the machine, on its socket.
#[derive(Debug, Default)]
pub struct Probe {
    socket: Option<PathBuf>,
}

impl Probe {
    pub fn new(socket: Option<PathBuf>) -> Self {
        Self { socket }
    }

    /// GETs `path` (with its query) of the probe's API, as JSON.
    pub async fn get(&self, path: &str) -> Result<Value, ProbeError> {
        let socket = self.socket.as_ref().ok_or(ProbeError::NotInstalled)?;
        let answer = tokio::time::timeout(TIMEOUT, get(socket, path))
            .await
            .map_err(|_| ProbeError::Failed("The probe did not answer in time.".into()))?
            .map_err(|error| match error.kind() {
                // no socket, or a socket left by a probe that stopped
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
                    ProbeError::NotInstalled
                }
                _ => {
                    tracing::warn!(%error, path, "the probe did not answer");
                    ProbeError::Failed("The probe did not answer.".into())
                }
            })?;
        let (status, body) = answer;
        let value: Value = serde_json::from_slice(&body)
            .map_err(|_| ProbeError::Failed("The probe's answer is not JSON.".into()))?;
        if status != 200 {
            let message = value["error"]
                .as_str()
                .unwrap_or("The probe refused.")
                .to_owned();
            return Err(ProbeError::Refused(status, message));
        }
        Ok(value)
    }

    /// What the Pulse watches of the machine; none when the probe is not installed or did not
    /// answer.
    pub async fn health(&self) -> Option<Health> {
        let overview = self.get("/v1/overview").await.ok()?;
        serde_json::from_value::<OverviewHealth>(overview)
            .ok()
            .map(Health::from)
    }

    /// The memory of each container of the project that runs, by name, as the probe's overview
    /// tells it (kept 10 s by the probe); none without the probe.
    pub async fn container_memory(&self) -> Option<std::collections::HashMap<String, u64>> {
        let overview = self.get("/v1/overview").await.ok()?;
        Some(
            overview["containers"]
                .as_array()?
                .iter()
                .filter_map(|c| Some((c["name"].as_str()?.to_owned(), c["memory"].as_u64()?)))
                .collect(),
        )
    }

    /// The machine's memory and network counters (`GET /v1/host`, which reads `/proc` only);
    /// none when the probe is not installed, did not answer, or is older than that endpoint.
    pub async fn host(&self) -> Option<HostSample> {
        let now = self.get("/v1/host").await.ok()?;
        serde_json::from_value::<HostNow>(now)
            .ok()
            .map(HostSample::from)
    }
}

/// What the metrics of each minute (`crate::metrics`) take of the machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostSample {
    /// The memory in use: the total less what can be had without swapping.
    pub memory_used: Option<u64>,
    /// The bytes sent since the machine started, every interface but loopback; none from a
    /// probe older than this field.
    pub net_sent: Option<u64>,
}

#[derive(Deserialize)]
struct HostNow {
    host: HostCounters,
}

#[derive(Deserialize)]
struct HostCounters {
    memory: Option<MemoryCounters>,
    #[serde(default)]
    network: Option<NetworkCounters>,
}

#[derive(Deserialize)]
struct MemoryCounters {
    total: u64,
    available: u64,
}

#[derive(Deserialize)]
struct NetworkCounters {
    sent: u64,
}

impl From<HostNow> for HostSample {
    fn from(now: HostNow) -> Self {
        Self {
            memory_used: now
                .host
                .memory
                .map(|memory| memory.total.saturating_sub(memory.available)),
            net_sent: now.host.network.map(|network| network.sent),
        }
    }
}

/// What the Pulse watches of the machine.
#[derive(Debug, Default, PartialEq)]
pub struct Health {
    /// The share of the disk of Docker's data that is used, from 0 to 1.
    pub disk_used: Option<f64>,
    /// When the last daily dump of the database was written (Unix seconds), when there is one.
    pub last_backup: Option<u64>,
    /// Whether the probe could read the backups folder.
    pub backups_readable: bool,
    /// The daily dumps kept.
    pub backups_kept: usize,
    /// The machine's memory in use (the total less what is available), and its total, in bytes.
    pub memory_used: Option<u64>,
    pub memory_total: Option<u64>,
}

#[derive(Deserialize)]
struct OverviewHealth {
    host: HostHealth,
    backups: BackupsHealth,
}

#[derive(Deserialize)]
struct HostHealth {
    disk: Option<DiskHealth>,
    #[serde(default)]
    memory: Option<MemoryHealth>,
}

#[derive(Deserialize)]
struct MemoryHealth {
    total: u64,
    available: u64,
}

#[derive(Deserialize)]
struct DiskHealth {
    total: u64,
    available: u64,
}

#[derive(Deserialize)]
struct BackupsHealth {
    files: Vec<BackupHealth>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct BackupHealth {
    kind: String,
    modified: u64,
}

impl From<OverviewHealth> for Health {
    fn from(overview: OverviewHealth) -> Self {
        Self {
            disk_used: overview
                .host
                .disk
                .filter(|disk| disk.total > 0)
                .map(|disk| 1.0 - disk.available as f64 / disk.total as f64),
            last_backup: overview
                .backups
                .files
                .iter()
                .filter(|file| file.kind == "daily")
                .map(|file| file.modified)
                .max(),
            backups_readable: overview.backups.error.is_none(),
            backups_kept: overview
                .backups
                .files
                .iter()
                .filter(|file| file.kind == "daily")
                .count(),
            memory_used: overview
                .host
                .memory
                .as_ref()
                .map(|memory| memory.total.saturating_sub(memory.available)),
            memory_total: overview.host.memory.as_ref().map(|memory| memory.total),
        }
    }
}

/// Whether `name` may be a container of the project, as the probe checks it too: the hub's
/// (`rustcraft-hub-…`) and the worlds' (`rustcraft-realm-…`).
pub fn is_project_container(name: &str) -> bool {
    name.len() <= 128
        && ["rustcraft-hub-", "rustcraft-realm-"].iter().any(|prefix| {
            name.strip_prefix(prefix)
                .is_some_and(|rest| !rest.is_empty())
        })
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
        && !name.contains("..")
}

/// A GET in HTTP/1.0 over the socket: the probe closes the connection after its answer.
async fn get(socket: &std::path::Path, path: &str) -> io::Result<(u16, Vec<u8>)> {
    let mut stream = UnixStream::connect(socket).await?;
    stream
        .write_all(format!("GET {path} HTTP/1.0\r\nHost: probe\r\n\r\n").as_bytes())
        .await?;
    let mut bytes = Vec::new();
    (&mut stream)
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .await?;
    if bytes.len() > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the answer is too long",
        ));
    }
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "not an HTTP answer");
    let end = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(invalid)?;
    let head = std::str::from_utf8(&bytes[..end]).map_err(|_| invalid())?;
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a chunked answer to HTTP/1.0",
        ));
    }
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(invalid)?;
    Ok((status, bytes[end + 4..].to_vec()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn without_its_socket_the_probe_is_not_installed() {
        assert_eq!(
            Probe::default().get("/v1/overview").await,
            Err(ProbeError::NotInstalled)
        );
        let missing = std::env::temp_dir().join(format!("no-probe-{}.sock", std::process::id()));
        let probe = Probe::new(Some(missing));
        assert_eq!(
            probe.get("/v1/overview").await,
            Err(ProbeError::NotInstalled)
        );
        assert_eq!(probe.health().await, None);
    }

    #[test]
    fn the_health_is_the_disk_and_the_last_daily_dump() {
        let overview: OverviewHealth = serde_json::from_value(json!({
            "host": {"disk": {"total": 100, "available": 10}},
            "backups": {"files": [
                {"kind": "update", "modified": 900},
                {"kind": "daily", "modified": 500},
                {"kind": "daily", "modified": 700},
            ], "error": null},
        }))
        .unwrap();
        let health = Health::from(overview);
        assert!((health.disk_used.unwrap() - 0.9).abs() < 1e-9);
        assert_eq!(health.last_backup, Some(700));
        assert!(health.backups_readable);
    }

    #[test]
    fn the_host_sample_is_the_memory_used_and_the_bytes_sent() {
        let now: HostNow = serde_json::from_value(json!({
            "at": 1,
            "host": {
                "memory": {"total": 800, "available": 300, "swap_total": 0, "swap_free": 0},
                "network": {"received": 5, "sent": 9},
            },
        }))
        .unwrap();
        assert_eq!(
            HostSample::from(now),
            HostSample {
                memory_used: Some(500),
                net_sent: Some(9)
            }
        );
        // a probe without the network counters
        let old: HostNow = serde_json::from_value(json!({"host": {"memory": null}})).unwrap();
        assert_eq!(HostSample::from(old), HostSample::default());
    }

    #[test]
    fn only_a_name_of_the_project_goes_to_the_probe() {
        assert!(is_project_container("rustcraft-hub-hub-1"));
        assert!(is_project_container(
            "rustcraft-realm-00000000-0000-0000-0000-00000000007a"
        ));
        assert!(!is_project_container("caddy"));
        assert!(!is_project_container("rustcraft-hub-"));
        assert!(!is_project_container("rustcraft-hub-a/../../x"));
        assert!(!is_project_container("rustcraft-hub-a?tail=9"));
        assert!(!is_project_container("rustcraft-hub-a b"));
    }
}
