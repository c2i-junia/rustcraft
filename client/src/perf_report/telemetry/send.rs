//! Sending the spool to the hub, on a thread of its own: the oldest file first, 4 a minute at
//! most, waiting longer after each failure (30 s, doubling to 10 min). A file the hub refuses
//! for what it is (400, 413) is dropped; one it could not take (429, 5xx, no answer) waits. The
//! installation registers once (`installation.ron`), and again once when the hub no longer
//! knows its key (401). A failure is logged once, until a file goes through again.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use bevy::log::{info, warn};
use rustcraft_protocol::telemetry::{gunzip_limited, Registered, TELEMETRY_HEADER};
use serde::{Deserialize, Serialize};

use super::spool::{Item, Spool};

/// What the game keeps of its installation on the hub, in the telemetry folder.
pub const INSTALLATION_FILE: &str = "installation.ron";
/// The last batch the hub took, in clear, for the curious player.
pub const LAST_BATCH_FILE: &str = "last-batch.json";
/// How long a call to the hub may take.
const TIMEOUT: Duration = Duration::from_secs(10);
/// How long a rate-limited call waits when the hub does not say.
const RATE_LIMITED_WAIT: Duration = Duration::from_secs(60);
/// A last batch larger than this, once decompressed, is not written in clear.
const LAST_BATCH_LIMIT: usize = 4 * 1024 * 1024;

/// How fast the sender may go.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Requests a minute at most (the hub takes 4 batches a minute).
    pub per_minute: usize,
    pub backoff_first: Duration,
    pub backoff_max: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            per_minute: 4,
            backoff_first: Duration::from_secs(30),
            backoff_max: Duration::from_secs(600),
        }
    }
}

/// What to do with a file after the hub's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Taken: the file goes.
    Accepted,
    /// Refused for what it is: sending it again would not help, the file goes.
    Drop,
    /// Not taken this time (the hub is down, failing, or older than telemetry): the file stays,
    /// and the next try waits longer.
    Retry,
    /// Too many lately: the file stays, and the next try waits as the hub says.
    RateLimited,
    /// The hub does not know the installation's key: register again.
    Unauthorized,
}

/// The verdict of the hub's `status` for `item`, none when it did not answer.
pub fn verdict(status: Option<u16>, item: &Item) -> Verdict {
    match status {
        Some(200..=299) => Verdict::Accepted,
        Some(400 | 413 | 415 | 422) => Verdict::Drop,
        Some(401 | 403) => Verdict::Unauthorized,
        // a snapshot past the day's cap of the installation: tomorrow is too late
        Some(429) if matches!(item, Item::Snapshot { .. }) => Verdict::Drop,
        Some(429) => Verdict::RateLimited,
        _ => Verdict::Retry,
    }
}

/// When the next request may go: the rate and the wait after failures.
#[derive(Debug)]
pub struct Pace {
    limits: Limits,
    sent: VecDeque<Instant>,
    failures: u32,
    not_before: Option<Instant>,
}

impl Pace {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            sent: VecDeque::new(),
            failures: 0,
            not_before: None,
        }
    }

    /// How long to wait before the next request, none if it may go now.
    pub fn wait(&mut self, now: Instant) -> Option<Duration> {
        if let Some(at) = self.not_before.filter(|at| *at > now) {
            return Some(at - now);
        }
        let minute = Duration::from_secs(60);
        while self
            .sent
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= minute)
        {
            self.sent.pop_front();
        }
        if self.sent.len() >= self.limits.per_minute {
            return self.sent.front().map(|at| *at + minute - now);
        }
        None
    }

    pub fn sent(&mut self, now: Instant) {
        self.sent.push_back(now);
    }

    pub fn succeeded(&mut self) {
        self.failures = 0;
        self.not_before = None;
    }

    /// Counts a failure, and returns how long the next try waits.
    pub fn failed(&mut self, now: Instant) -> Duration {
        self.failures += 1;
        let doublings = (self.failures - 1).min(16);
        let wait = (self.limits.backoff_first * 2u32.pow(doublings)).min(self.limits.backoff_max);
        self.not_before = Some(now + wait);
        wait
    }

    /// The hub asked to wait `after` (60 s when it does not say).
    pub fn rate_limited(&mut self, now: Instant, after: Option<Duration>) {
        let wait = after
            .unwrap_or(RATE_LIMITED_WAIT)
            .min(self.limits.backoff_max);
        self.not_before = Some(now + wait);
    }
}

/// The installation on the hub, as `installation.ron` keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Installation {
    /// The hub it is registered on: another hub registers anew.
    pub hub: String,
    pub id: uuid::Uuid,
    pub key: String,
}

impl Installation {
    fn header(&self) -> String {
        format!("{}:{}", self.id, self.key)
    }
}

pub fn load_installation(folder: &Path, hub: &str) -> Option<Installation> {
    let text = std::fs::read_to_string(folder.join(INSTALLATION_FILE)).ok()?;
    ron::from_str::<Installation>(&text)
        .ok()
        .filter(|i| rustcraft_protocol::hub_base(&i.hub) == rustcraft_protocol::hub_base(hub))
}

fn save_installation(folder: &Path, installation: &Installation) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let text = ron::ser::to_string(installation).map_err(std::io::Error::other)?;
    crate::atomic_write::write_atomically(&folder.join(INSTALLATION_FILE), text.as_bytes(), true)
}

/// The hub and how the player is known there.
#[derive(Clone, Debug, PartialEq)]
pub struct HubLink {
    pub url: String,
    /// The game session of the account logged in to this hub, which links the data to it.
    pub bearer: Option<String>,
}

/// What the game tells the sender.
#[derive(Debug)]
pub enum ToSend {
    /// Whether telemetry is on: off, nothing is sent and the spool waits.
    Enable(bool),
    Hub(HubLink),
    /// A file was added to the spool.
    Wake,
    Stop,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .into()
}

fn url(hub: &str, path: &str) -> String {
    format!("{}{path}", rustcraft_protocol::hub_base(hub))
}

/// Registers a new installation on `hub`, kept in `folder`.
pub fn register(agent: &ureq::Agent, folder: &Path, hub: &str) -> Result<Installation, String> {
    let mut response = agent
        .post(url(hub, "/v1/telemetry/installations"))
        .send_empty()
        .map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("the hub answered {status}"));
    }
    let registered: Registered = response
        .body_mut()
        .read_json()
        .map_err(|e| e.to_string())?;
    let installation = Installation {
        hub: hub.to_string(),
        id: registered.id,
        key: registered.key,
    };
    save_installation(folder, &installation).map_err(|e| e.to_string())?;
    Ok(installation)
}

/// What a request got: the status and the `Retry-After` the hub gave, or none for no answer.
struct Answer {
    status: Option<u16>,
    retry_after: Option<Duration>,
}

fn post_file(
    agent: &ureq::Agent,
    link: &HubLink,
    installation: &Installation,
    item: &Item,
    bytes: &[u8],
) -> Answer {
    let path = match item {
        Item::Batch => "/v1/telemetry/batches".to_string(),
        Item::Snapshot { session, t, reason } => {
            format!("/v1/telemetry/snapshots?session={session}&t={t}&reason={reason}")
        }
    };
    let mut request = agent
        .post(url(&link.url, &path))
        .header(TELEMETRY_HEADER, installation.header())
        .header("Content-Encoding", "gzip")
        .header("Content-Type", "application/json");
    if let Some(bearer) = &link.bearer {
        request = request.header("Authorization", format!("Bearer {bearer}"));
    }
    match request.send(bytes) {
        Ok(response) => Answer {
            status: Some(response.status().as_u16()),
            retry_after: response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(Duration::from_secs),
        },
        Err(_) => Answer {
            status: None,
            retry_after: None,
        },
    }
}

/// Writes a batch the hub took, in clear, to `last-batch.json`.
fn write_last_batch(folder: &Path, gzipped: &[u8]) {
    let Ok(json) = gunzip_limited(gzipped, LAST_BATCH_LIMIT) else {
        return;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&json) else {
        return;
    };
    if let Ok(pretty) = serde_json::to_vec_pretty(&value) {
        let _ = crate::atomic_write::write_atomically(
            &folder.join(LAST_BATCH_FILE),
            &pretty,
            false,
        );
    }
}

/// Logs at most one warning a minute, and says when things work again.
struct Quiet {
    last: Option<Instant>,
    failing: bool,
}

impl Quiet {
    fn warn(&mut self, now: Instant, text: impl FnOnce() -> String) {
        self.failing = true;
        if self
            .last
            .is_none_or(|at| now.saturating_duration_since(at) >= Duration::from_secs(60))
        {
            self.last = Some(now);
            warn!("Telemetry: {}", text());
        }
    }

    fn worked(&mut self) {
        if std::mem::take(&mut self.failing) {
            info!("Telemetry: the hub takes the data again");
        }
    }
}

/// The sender's loop: runs until `Stop`, or until the game drops its end of the channel.
pub fn run(
    commands: Receiver<ToSend>,
    folder: PathBuf,
    mut link: Option<HubLink>,
    mut enabled: bool,
    limits: Limits,
) {
    let spool = Spool::new(folder.join("spool"));
    let agent = agent();
    let mut pace = Pace::new(limits);
    let mut quiet = Quiet {
        last: None,
        failing: false,
    };
    // whether the key was refused since the last registration: a second refusal waits
    let mut registered_again = false;
    loop {
        // what the game said, waiting when there is nothing to do yet
        let wait = match (&link, enabled, spool.oldest()) {
            (Some(_), true, Some(_)) => pace.wait(Instant::now()),
            _ => Some(Duration::MAX),
        };
        let command = match wait {
            Some(wait) => match commands.recv_timeout(wait.min(Duration::from_secs(3600))) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match commands.try_recv() {
                Ok(command) => Some(command),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            },
        };
        if let Some(command) = command {
            match command {
                ToSend::Enable(on) => enabled = on,
                ToSend::Hub(new) => {
                    if link.as_ref().is_none_or(|l| l.url != new.url) {
                        pace.succeeded();
                    }
                    link = Some(new);
                }
                ToSend::Wake => {}
                ToSend::Stop => return,
            }
            continue;
        }
        let (Some(hub), true) = (&link, enabled) else {
            continue;
        };
        let Some(file) = spool.oldest() else {
            continue;
        };
        let now = Instant::now();
        if pace.wait(now).is_some() {
            continue;
        }
        let installation = match load_installation(&folder, &hub.url) {
            Some(installation) => installation,
            None => {
                pace.sent(now);
                match register(&agent, &folder, &hub.url) {
                    Ok(installation) => installation,
                    Err(error) => {
                        let wait = pace.failed(now);
                        quiet.warn(now, || {
                            format!(
                                "could not register on the hub ({error}), trying again in {} s",
                                wait.as_secs()
                            )
                        });
                        continue;
                    }
                }
            }
        };
        let (Some(item), Ok(bytes)) = (Item::of(&file), std::fs::read(&file)) else {
            // gone meanwhile (erased), or not ours
            let _ = std::fs::remove_file(&file);
            continue;
        };
        pace.sent(now);
        let answer = post_file(&agent, hub, &installation, &item, &bytes);
        match verdict(answer.status, &item) {
            Verdict::Accepted => {
                let _ = std::fs::remove_file(&file);
                if item == Item::Batch {
                    write_last_batch(&folder, &bytes);
                }
                pace.succeeded();
                registered_again = false;
                quiet.worked();
            }
            Verdict::Drop => {
                let _ = std::fs::remove_file(&file);
                quiet.warn(now, || {
                    format!(
                        "the hub refused a file ({}), dropped",
                        answer.status.unwrap_or_default()
                    )
                });
            }
            Verdict::RateLimited => pace.rate_limited(now, answer.retry_after),
            Verdict::Retry => {
                let wait = pace.failed(now);
                quiet.warn(now, || match answer.status {
                    Some(status) => format!(
                        "the hub answered {status}, trying again in {} s",
                        wait.as_secs()
                    ),
                    None => format!(
                        "the hub cannot be reached, trying again in {} s",
                        wait.as_secs()
                    ),
                });
            }
            Verdict::Unauthorized if !registered_again => {
                // the hub forgot the installation: a new one
                let _ = std::fs::remove_file(folder.join(INSTALLATION_FILE));
                registered_again = true;
            }
            Verdict::Unauthorized => {
                let wait = pace.failed(now);
                quiet.warn(now, || {
                    format!(
                        "the hub refuses the installation's key, trying again in {} s",
                        wait.as_secs()
                    )
                });
            }
        }
    }
}

/// Erases on `hub` everything this installation sent, then the spool, the installation and the
/// last batch kept in `folder`. When the hub cannot be reached, nothing is removed: the key is
/// what erases.
pub fn erase(folder: &Path, hub: &str) -> Result<(), String> {
    if let Some(installation) = load_installation(folder, hub) {
        let response = agent()
            .delete(url(hub, &format!("/v1/telemetry/installations/{}", installation.id)))
            .header(TELEMETRY_HEADER, installation.header())
            .call()
            .map_err(|e| e.to_string())?;
        match response.status().as_u16() {
            // 401, 404: the hub no longer knows it
            200..=299 | 401 | 404 => {}
            status => return Err(format!("the hub answered {status}")),
        }
    }
    Spool::new(folder.join("spool")).clear();
    for file in [INSTALLATION_FILE, LAST_BATCH_FILE] {
        let _ = std::fs::remove_file(folder.join(file));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::test_hub::{Canned, TestHub};
    use rustcraft_protocol::telemetry::{gzip, ClientBatch, TELEMETRY_SCHEMA};
    use std::sync::mpsc::channel;
    use uuid::Uuid;

    #[test]
    fn the_hub_s_answer_says_whether_a_file_goes_waits_or_is_sent_again() {
        let batch = Item::Batch;
        let snapshot = Item::Snapshot {
            session: Uuid::nil(),
            t: 1.,
            reason: "mark".into(),
        };
        assert_eq!(verdict(Some(200), &batch), Verdict::Accepted);
        assert_eq!(verdict(Some(201), &snapshot), Verdict::Accepted);
        assert_eq!(verdict(Some(400), &batch), Verdict::Drop);
        assert_eq!(verdict(Some(413), &batch), Verdict::Drop);
        assert_eq!(verdict(Some(401), &batch), Verdict::Unauthorized);
        assert_eq!(verdict(Some(429), &batch), Verdict::RateLimited);
        assert_eq!(verdict(Some(429), &snapshot), Verdict::Drop);
        assert_eq!(verdict(Some(500), &batch), Verdict::Retry);
        assert_eq!(verdict(Some(503), &batch), Verdict::Retry);
        // a hub older than telemetry
        assert_eq!(verdict(Some(404), &batch), Verdict::Retry);
        assert_eq!(verdict(None, &batch), Verdict::Retry);
    }

    #[test]
    fn four_requests_a_minute_and_a_longer_wait_after_each_failure() {
        let mut pace = Pace::new(Limits::default());
        let start = Instant::now();
        for i in 0..4 {
            let now = start + Duration::from_secs(i);
            assert_eq!(pace.wait(now), None);
            pace.sent(now);
        }
        // the fifth waits for the first to be a minute old
        assert_eq!(
            pace.wait(start + Duration::from_secs(10)),
            Some(Duration::from_secs(50))
        );
        assert_eq!(pace.wait(start + Duration::from_secs(60)), None);

        let now = start + Duration::from_secs(100);
        assert_eq!(pace.failed(now), Duration::from_secs(30));
        assert_eq!(pace.wait(now), Some(Duration::from_secs(30)));
        assert_eq!(pace.failed(now), Duration::from_secs(60));
        assert_eq!(pace.failed(now), Duration::from_secs(120));
        for _ in 0..10 {
            pace.failed(now);
        }
        assert_eq!(pace.failed(now), Duration::from_secs(600), "at most 10 min");
        pace.succeeded();
        assert_eq!(pace.wait(now), None);
        assert_eq!(pace.failed(now), Duration::from_secs(30), "starts over");

        pace.succeeded();
        pace.rate_limited(now, Some(Duration::from_secs(5)));
        assert_eq!(pace.wait(now), Some(Duration::from_secs(5)));
        pace.rate_limited(now, None);
        assert_eq!(pace.wait(now), Some(Duration::from_secs(60)));
    }

    fn batch(seq: u32) -> Vec<u8> {
        gzip(
            &serde_json::to_vec(&ClientBatch {
                schema: TELEMETRY_SCHEMA,
                session: Uuid::from_u128(1),
                seq,
                started_at_ms: 0,
                header: None,
                seconds: vec![],
                minutes: vec![],
                events: vec![],
                ended: false,
            })
            .unwrap(),
        )
    }

    fn registered(id: u128, key: &str) -> Canned {
        Canned::ok(&format!(r#"{{"id":"{}","key":"{key}"}}"#, Uuid::from_u128(id)))
    }

    /// Runs the sender over `spool` until it made `requests` requests to `hub`.
    fn send_until(hub: &TestHub, folder: &Path, bearer: Option<&str>, requests: usize) {
        let (tx, rx) = channel();
        let link = HubLink {
            url: hub.url.clone(),
            bearer: bearer.map(str::to_string),
        };
        let folder = folder.to_path_buf();
        let limits = Limits {
            per_minute: 100,
            backoff_first: Duration::from_millis(10),
            backoff_max: Duration::from_millis(20),
        };
        let thread = std::thread::spawn(move || run(rx, folder, Some(link), true, limits));
        let start = Instant::now();
        while hub.requests().len() < requests {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{:?}",
                hub.requests()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        tx.send(ToSend::Stop).unwrap();
        thread.join().unwrap();
    }

    #[test]
    fn the_spool_goes_to_the_hub_in_order_with_the_installation_s_key() {
        let folder = tempfile::tempdir().unwrap();
        let spool = Spool::new(folder.path().join("spool"));
        for seq in 0..3 {
            spool.push(&Item::Batch, &batch(seq)).unwrap();
        }
        let snapshot = Item::Snapshot {
            session: Uuid::from_u128(1),
            t: 12.5,
            reason: "mark".into(),
        };
        spool.push(&snapshot, &gzip(b"{}")).unwrap();
        let hub = TestHub::routes(vec![
            (
                "POST",
                "/v1/telemetry/installations".into(),
                vec![registered(9, "k1"), registered(10, "k2")],
            ),
            (
                "POST",
                "/v1/telemetry/batches".into(),
                vec![
                    // the first is refused: dropped; the second taken; the third waits once
                    Canned::error(400, "bad_request", "schema"),
                    Canned::empty(200),
                    Canned::error(503, "unavailable", "busy"),
                    // the key was forgotten: registers again, then it goes
                    Canned::error(401, "unauthorized", "who"),
                    Canned::empty(200),
                ],
            ),
            (
                "POST",
                "/v1/telemetry/snapshots".into(),
                vec![Canned::ok(r#"{"id":"00000000-0000-0000-0000-000000000001"}"#)],
            ),
        ]);
        send_until(&hub, folder.path(), Some("game-session"), 8);
        let requests = hub.requests();
        let routes: Vec<&str> = requests.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(
            routes,
            [
                "/v1/telemetry/installations",
                "/v1/telemetry/batches",
                "/v1/telemetry/batches",
                "/v1/telemetry/batches",
                "/v1/telemetry/batches",
                "/v1/telemetry/installations",
                "/v1/telemetry/batches",
                "/v1/telemetry/snapshots?session=00000000-0000-0000-0000-000000000001&t=12.5&reason=mark",
            ]
        );
        let first = &requests[1];
        assert_eq!(
            first.header(TELEMETRY_HEADER),
            Some(format!("{}:k1", Uuid::from_u128(9)).as_str())
        );
        assert_eq!(first.header("authorization"), Some("Bearer game-session"));
        assert_eq!(first.header("content-encoding"), Some("gzip"));
        let sent: ClientBatch =
            serde_json::from_slice(&gunzip_limited(&first.bytes, 1 << 20).unwrap()).unwrap();
        assert_eq!(sent.seq, 0);
        let again = &requests[6];
        assert_eq!(
            again.header(TELEMETRY_HEADER),
            Some(format!("{}:k2", Uuid::from_u128(10)).as_str())
        );
        // all sent or dropped; the last batch taken is there in clear
        assert!(spool.files().is_empty());
        let last: ClientBatch = serde_json::from_slice(
            &std::fs::read(folder.path().join(LAST_BATCH_FILE)).unwrap(),
        )
        .unwrap();
        assert_eq!(last.seq, 2);
        assert_eq!(
            load_installation(folder.path(), &hub.url).map(|i| i.key),
            Some("k2".into())
        );
    }

    #[test]
    fn off_or_with_the_hub_down_the_spool_waits() {
        let folder = tempfile::tempdir().unwrap();
        let spool = Spool::new(folder.path().join("spool"));
        spool.push(&Item::Batch, &batch(0)).unwrap();
        let hub = TestHub::routes(vec![]);

        // off: nothing goes
        let (tx, rx) = channel();
        let link = HubLink {
            url: hub.url.clone(),
            bearer: None,
        };
        let dir = folder.path().to_path_buf();
        let off = std::thread::spawn(move || run(rx, dir, Some(link), false, Limits::default()));
        std::thread::sleep(Duration::from_millis(200));
        tx.send(ToSend::Stop).unwrap();
        off.join().unwrap();
        assert!(hub.requests().is_empty());

        // on, a hub that answers 404 to all: registering fails, the batch stays
        send_until(&hub, folder.path(), None, 2);
        assert_eq!(spool.files().len(), 1);
    }

    #[test]
    fn erasing_asks_the_hub_then_forgets_everything_kept() {
        let folder = tempfile::tempdir().unwrap();
        let spool = Spool::new(folder.path().join("spool"));
        spool.push(&Item::Batch, &batch(0)).unwrap();
        let down = TestHub::start(vec![Canned::error(500, "internal", "down")]);
        let installation = Installation {
            hub: down.url.clone(),
            id: Uuid::from_u128(3),
            key: "secret".into(),
        };
        save_installation(folder.path(), &installation).unwrap();
        assert!(erase(folder.path(), &down.url).is_err());
        assert_eq!(spool.files().len(), 1, "kept when the hub could not erase");

        let hub = TestHub::start(vec![Canned::empty(204)]);
        save_installation(
            folder.path(),
            &Installation {
                hub: hub.url.clone(),
                ..installation
            },
        )
        .unwrap();
        erase(folder.path(), &hub.url).unwrap();
        let request = &hub.requests()[0];
        assert_eq!(request.method, "DELETE");
        assert_eq!(
            request.path,
            format!("/v1/telemetry/installations/{}", Uuid::from_u128(3))
        );
        assert_eq!(
            request.header(TELEMETRY_HEADER),
            Some(format!("{}:secret", Uuid::from_u128(3)).as_str())
        );
        assert!(spool.files().is_empty());
        assert!(!folder.path().join(INSTALLATION_FILE).exists());
    }
}
