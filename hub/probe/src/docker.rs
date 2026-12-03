//! What the probe reads of Docker, on its socket, in GETs only: the containers of the project,
//! their memory and their logs, and the size of the volumes. No other container is ever named
//! to Docker: a name is checked by [`is_project_container`] first.

use std::{io, path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::task::JoinSet;

use crate::http;

/// The containers of the project: the hub's (Compose's `rustcraft-hub-<service>-<n>`) and the
/// worlds' (the agent's `rustcraft-realm-<uuid>`).
pub const PREFIXES: [&str; 2] = ["rustcraft-hub-", "rustcraft-realm-"];
/// The volumes of the project: the worlds' and Compose's (`rustcraft-hub_db-data`).
const VOLUME_PREFIXES: [&str; 2] = ["rustcraft-realm-", "rustcraft-hub_"];
/// The longest name of a container.
const NAME_LENGTH: usize = 128;
/// How long Docker may take to answer.
const TIMEOUT: Duration = Duration::from_secs(10);
/// The most a list or stats answer may hold.
const LIST_LIMIT: usize = 4 * 1024 * 1024;
/// The most a logs answer may hold.
pub const LOGS_LIMIT: usize = 16 * 1024 * 1024;

/// Whether `name` is that of a container of the project, and made only of what Docker's names
/// and a path segment allow: the only names the probe gives Docker.
pub fn is_project_container(name: &str) -> bool {
    name.len() <= NAME_LENGTH
        && PREFIXES.iter().any(|prefix| {
            name.strip_prefix(prefix)
                .is_some_and(|rest| !rest.is_empty())
        })
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
        && !name.contains("..")
}

/// A container of the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Container {
    pub name: String,
    /// `hub` or `realm`.
    pub kind: &'static str,
    /// `running`, `exited`, `restarting`…
    pub state: String,
    /// Docker's words for it: `Up 2 days (healthy)`, `Exited (0) 5 minutes ago`.
    pub status: String,
    pub image: String,
    /// Unix seconds.
    pub created: i64,
    /// The memory it uses, as `docker stats` counts it, when it runs.
    pub memory: Option<u64>,
}

/// A volume of the project and its size on the disk, when Docker measured it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Volume {
    pub name: String,
    pub size: Option<u64>,
}

/// A line of a container's log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LogLine {
    /// Docker's time of the line, RFC 3339.
    pub at: String,
    /// `out` or `err`.
    pub stream: &'static str,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Docker {
    socket: PathBuf,
}

impl Docker {
    pub fn new(socket: PathBuf) -> Self {
        Self { socket }
    }

    async fn get(&self, path: &str, limit: usize) -> io::Result<http::Answer> {
        let answer = http::get(&self.socket, path, limit, TIMEOUT).await?;
        if answer.status != 200 {
            return Err(io::Error::other(format!(
                "Docker answered {} to {}",
                answer.status,
                path.split('?').next().unwrap_or(path)
            )));
        }
        Ok(answer)
    }

    async fn json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> io::Result<T> {
        let answer = self.get(path, LIST_LIMIT).await?;
        serde_json::from_slice(&answer.body).map_err(|error| io::Error::other(error.to_string()))
    }

    /// The containers of the project, running or not, by name, with the memory of those that run.
    pub async fn containers(&self) -> io::Result<Vec<Container>> {
        // a regular expression on the names, which the probe checks again after
        let listed: Vec<ContainerJson> = self
            .json("/containers/json?all=1&filters=%7B%22name%22%3A%5B%22%5E%2Frustcraft-%22%5D%7D")
            .await?;
        let mut containers: Vec<Container> = listed.into_iter().filter_map(container).collect();
        containers.sort_by(|a, b| a.name.cmp(&b.name));
        let mut stats = JoinSet::new();
        for (index, container) in containers.iter().enumerate() {
            if container.state == "running" {
                let docker = self.clone();
                let name = container.name.clone();
                stats.spawn(async move { (index, docker.memory(&name).await) });
            }
        }
        while let Some(done) = stats.join_next().await {
            if let Ok((index, memory)) = done {
                containers[index].memory = memory;
            }
        }
        Ok(containers)
    }

    /// The memory `name` uses: its usage less the page cache it may give back, as `docker
    /// stats` shows it.
    async fn memory(&self, name: &str) -> Option<u64> {
        if !is_project_container(name) {
            return None;
        }
        let stats: Value = self
            .json(&format!("/containers/{name}/stats?stream=0&one-shot=1"))
            .await
            .ok()?;
        memory_of(&stats)
    }

    /// The last `tail` lines of the log of `name`, a container of the project, oldest first.
    pub async fn logs(&self, name: &str, tail: u32) -> io::Result<Vec<LogLine>> {
        if !is_project_container(name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a container of the project",
            ));
        }
        let answer = self
            .get(
                &format!("/containers/{name}/logs?stdout=1&stderr=1&timestamps=1&tail={tail}"),
                LOGS_LIMIT,
            )
            .await?;
        let multiplexed =
            !answer.content_type.contains("raw-stream") && is_multiplexed(&answer.body);
        Ok(log_lines(&answer.body, multiplexed))
    }

    /// The volumes of the project and their size. Docker measures them all, which takes a while
    /// on a large disk: the caller keeps the answer.
    pub async fn volumes(&self) -> io::Result<Vec<Volume>> {
        let usage: Value = self.json("/system/df?type=volume").await?;
        let mut volumes = volumes_of(&usage);
        volumes.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(volumes)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ContainerJson {
    #[serde(default)]
    names: Vec<String>,
    #[serde(default)]
    image: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    created: i64,
}

fn container(json: ContainerJson) -> Option<Container> {
    let name = json
        .names
        .iter()
        .map(|name| name.trim_start_matches('/'))
        .find(|name| is_project_container(name))?
        .to_owned();
    let kind = if name.starts_with(PREFIXES[0]) {
        "hub"
    } else {
        "realm"
    };
    Some(Container {
        name,
        kind,
        state: json.state,
        status: json.status,
        image: json.image,
        created: json.created,
        memory: None,
    })
}

/// The memory of a container's stats, less its inactive page cache (cgroup v2, then v1).
fn memory_of(stats: &Value) -> Option<u64> {
    let memory = &stats["memory_stats"];
    let usage = memory["usage"].as_u64()?;
    let cache = ["inactive_file", "total_inactive_file"]
        .iter()
        .find_map(|key| memory["stats"][key].as_u64())
        .unwrap_or(0);
    Some(usage.saturating_sub(cache))
}

/// The volumes of the project in an answer of `/system/df`: `Volumes`, or the `Items` of
/// `VolumeUsage` that later versions of the API give.
fn volumes_of(usage: &Value) -> Vec<Volume> {
    let items = usage["Volumes"]
        .as_array()
        .or_else(|| usage["VolumeUsage"]["Items"].as_array())
        .or_else(|| usage["VolumesUsage"]["Items"].as_array());
    items
        .into_iter()
        .flatten()
        .filter_map(|volume| {
            let name = volume["Name"].as_str()?;
            VOLUME_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix))
                .then(|| Volume {
                    name: name.to_owned(),
                    // -1 when Docker did not measure it
                    size: volume["UsageData"]["Size"].as_u64(),
                })
        })
        .collect()
}

/// Whether a log answer is in Docker's frames (a container without a terminal): each begins
/// with its stream (0, 1 or 2) and three zeros.
fn is_multiplexed(body: &[u8]) -> bool {
    body.len() >= 8 && body[0] <= 2 && body[1..4] == [0, 0, 0]
}

/// The lines of a log answer: in frames of `[stream, 0, 0, 0, size (u32, big-endian)]` and
/// their bytes, or raw (a container with a terminal, all on `out`). Each line begins with
/// Docker's time.
pub fn log_lines(body: &[u8], multiplexed: bool) -> Vec<LogLine> {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut lines = Vec::new();
    if multiplexed {
        let mut rest = body;
        while rest.len() >= 8 {
            let size = u32::from_be_bytes([rest[4], rest[5], rest[6], rest[7]]) as usize;
            let Some(payload) = rest.get(8..8 + size) else {
                break;
            };
            let stream = if rest[0] == 2 { &mut err } else { &mut out };
            stream.extend_from_slice(payload);
            take_lines(stream, if rest[0] == 2 { "err" } else { "out" }, &mut lines);
            rest = &rest[8 + size..];
        }
    } else {
        out.extend_from_slice(body);
        take_lines(&mut out, "out", &mut lines);
    }
    // what is left without its newline is a line too
    for (buffer, stream) in [(out, "out"), (err, "err")] {
        if !buffer.is_empty() {
            lines.push(line(&buffer, stream));
        }
    }
    lines.sort_by(|a, b| a.at.cmp(&b.at));
    lines
}

/// Moves the whole lines of `buffer` to `lines`.
fn take_lines(buffer: &mut Vec<u8>, stream: &'static str, lines: &mut Vec<LogLine>) {
    while let Some(end) = buffer.iter().position(|&b| b == b'\n') {
        let rest = buffer.split_off(end + 1);
        lines.push(line(&buffer[..end], stream));
        *buffer = rest;
    }
}

/// The longest text of a line kept, in bytes.
const LINE_LENGTH: usize = 4096;

fn line(bytes: &[u8], stream: &'static str) -> LogLine {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_end_matches('\r');
    let (at, text) = match text.split_once(' ') {
        Some((at, text)) if at.len() >= 20 && at.as_bytes()[4] == b'-' => (at, text),
        _ => ("", text),
    };
    let mut text = strip_ansi(text);
    if text.len() > LINE_LENGTH {
        let mut end = LINE_LENGTH;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push('…');
    }
    LogLine {
        at: at.to_owned(),
        stream,
        text,
    }
}

/// `text` without the escape sequences of terminal colours, and without control characters.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                // parameters, then the final letter
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() || c == '~' {
                        break;
                    }
                }
            }
        } else if c == '\t' {
            out.push(' ');
        } else if !c.is_control() {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_the_containers_of_the_project_are_named() {
        assert!(is_project_container("rustcraft-hub-hub-1"));
        assert!(is_project_container("rustcraft-hub-realm-agent-1"));
        assert!(is_project_container(
            "rustcraft-realm-00000000-0000-0000-0000-00000000007a"
        ));
        assert!(!is_project_container("rustcraft-hub-"));
        assert!(!is_project_container("rustcraft-realm-"));
        assert!(!is_project_container("postgres"));
        assert!(!is_project_container("caddy"));
        assert!(!is_project_container("rustcraft-hubby"));
        assert!(!is_project_container("rustcraft-hub-../../images/json"));
        assert!(!is_project_container("rustcraft-hub-x/logs"));
        assert!(!is_project_container("rustcraft-hub-x?all=1"));
        assert!(!is_project_container("rustcraft-hub-x%2F"));
        assert!(!is_project_container("rustcraft-hub-X"));
        assert!(!is_project_container(&format!(
            "rustcraft-hub-{}",
            "a".repeat(120)
        )));
    }

    #[test]
    fn a_listed_container_outside_the_project_is_left_out() {
        let listed = |names: &[&str]| ContainerJson {
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            image: "postgres:17".into(),
            state: "running".into(),
            status: "Up 2 days".into(),
            created: 7,
        };
        let db = container(listed(&["/rustcraft-hub-db-1"])).unwrap();
        assert_eq!((db.name.as_str(), db.kind), ("rustcraft-hub-db-1", "hub"));
        let world = container(listed(&["/rustcraft-realm-abc"])).unwrap();
        assert_eq!(world.kind, "realm");
        assert_eq!(container(listed(&["/rustcraft-other"])), None);
        assert_eq!(container(listed(&["/caddy"])), None);
    }

    #[test]
    fn the_memory_leaves_the_page_cache_out() {
        let v2 = json!({"memory_stats": {"usage": 1000, "stats": {"inactive_file": 300}}});
        assert_eq!(memory_of(&v2), Some(700));
        let v1 = json!({"memory_stats": {"usage": 1000, "stats": {"total_inactive_file": 100}}});
        assert_eq!(memory_of(&v1), Some(900));
        assert_eq!(memory_of(&json!({"memory_stats": {}})), None);
    }

    #[test]
    fn the_volumes_are_those_of_the_project() {
        let usage = json!({"Volumes": [
            {"Name": "rustcraft-realm-abc", "UsageData": {"Size": 4096, "RefCount": 1}},
            {"Name": "rustcraft-hub_db-data", "UsageData": {"Size": -1, "RefCount": 1}},
            {"Name": "other_pgdata", "UsageData": {"Size": 9, "RefCount": 1}},
        ]});
        assert_eq!(
            volumes_of(&usage),
            vec![
                Volume {
                    name: "rustcraft-realm-abc".into(),
                    size: Some(4096)
                },
                Volume {
                    name: "rustcraft-hub_db-data".into(),
                    size: None
                },
            ]
        );
        let later = json!({"VolumeUsage": {"Items": [{"Name": "rustcraft-realm-x", "UsageData": {"Size": 1}}]}});
        assert_eq!(volumes_of(&later).len(), 1);
    }

    fn frame(stream: u8, text: &str) -> Vec<u8> {
        let mut bytes = vec![stream, 0, 0, 0];
        bytes.extend_from_slice(&(text.len() as u32).to_be_bytes());
        bytes.extend_from_slice(text.as_bytes());
        bytes
    }

    #[test]
    fn the_frames_of_a_log_become_lines_in_time_order() {
        let mut body = frame(
            1,
            "2026-12-03T10:00:00.000000001Z \u{1b}[32m INFO\u{1b}[0m up\n",
        );
        body.extend(frame(
            2,
            "2026-12-03T10:00:01.000000000Z boom\n2026-12-03T10:00:02.0",
        ));
        body.extend(frame(2, "00000000Z half\n"));
        body.extend(frame(1, "2026-12-03T10:00:01.500000000Z middle"));
        assert!(is_multiplexed(&body));
        let lines = log_lines(&body, true);
        let texts: Vec<_> = lines
            .iter()
            .map(|line| (line.stream, line.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            [
                ("out", " INFO up"),
                ("err", "boom"),
                ("out", "middle"),
                ("err", "half")
            ]
        );
        assert_eq!(lines[0].at, "2026-12-03T10:00:00.000000001Z");
        let raw = log_lines(b"2026-12-03T10:00:00.000000001Z tty line\r\n", false);
        assert_eq!(raw[0].text, "tty line");
    }
}
