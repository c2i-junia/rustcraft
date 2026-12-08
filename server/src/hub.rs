//! What a server in hub mode learns from its hub: the keys that sign the certificates, read at
//! start and kept in the game folder for when the hub cannot be reached, and the revoked
//! certificates, read at start and every hour, and the accounts of the names of the players the
//! operators name. A hosted world also reads its members from the hub (`watch_realm`).

use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use bevy::log::{info, warn};
use ed25519_dalek::VerifyingKey;
use rustcraft_protocol::api::HallView;
use rustcraft_protocol::api::{
    Credit, ErrorBody, ErrorCode, GhostRun, GhostSaved, GhostUpload, HabitantsPolicy,
    HabitantsReport, HubKey, LobbyRequest, NetworkGameInfo, NetworkPlace, NetworkProfile,
    PartyCommand, PartyCommandRequest, PartyCommandResponse, PartyPresence, PartyPresenceResponse,
    PartyText, PhaseRequest, Profile, QueueRequest, RealmAddress, RealmConfig, ReportRequest,
    ResultsRequest, ResultsResponse, Revoked, WarningsDelivered, WellKnown, WorkshopAction,
    WorkshopRequest, WorkshopView,
};
use rustcraft_protocol::identity::key_from_hex;
use rustcraft_protocol::{hub_base, REALM_AUTH_SCHEME};
use serde::{Deserialize, Serialize};
use shared::HubTrust;
use uuid::Uuid;

use crate::network::permissions::Entry;
use crate::world::format::write_atomically;

/// The keys of the hub last read, in the game folder.
pub const HUB_KEYS_FILE: &str = "hub_keys.ron";

/// How long a call to the hub may take.
const TIMEOUT: Duration = Duration::from_secs(10);
/// How often the revoked certificates are read again.
const REVOCATIONS_EVERY: Duration = Duration::from_secs(3600);
/// How soon they are read again after a failed read.
const REVOCATIONS_RETRY: Duration = Duration::from_secs(5 * 60);
/// How often a hosted world reads its members.
pub const REALM_EVERY: Duration = Duration::from_secs(60);

#[derive(Serialize, Deserialize)]
struct CachedKeys {
    /// The hub they are the keys of.
    hub: String,
    keys: Vec<HubKey>,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .build()
        .into()
}

/// The keys of the hub at `url`, read from its well-known document and kept in
/// `HUB_KEYS_FILE` of `folder`; those of the file when the hub cannot be reached or sends no
/// valid key. An error when neither gives any: the server cannot check a player. `addresses`
/// are those the players reach the server at, normalized. No certificate is revoked yet
/// (`watch_revocations`).
pub fn hub_trust(url: &str, addresses: Vec<String>, folder: &Path) -> Result<HubTrust, String> {
    let url = hub_base(url).to_string();
    let path = folder.join(HUB_KEYS_FILE);
    let keys = match fetch_keys(&url) {
        Ok(keys) => {
            let cache = CachedKeys {
                hub: url.clone(),
                keys: keys.clone(),
            };
            let saved = ron::ser::to_string_pretty(&cache, Default::default())
                .map_err(std::io::Error::other)
                .and_then(|text| write_atomically(&path, text.as_bytes()));
            if let Err(err) = saved {
                warn!(
                    "Could not keep the keys of the hub in {}: {err}",
                    path.display()
                );
            }
            keys
        }
        Err(err) => {
            let cached = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| ron::from_str::<CachedKeys>(&text).ok())
                .filter(|cache| cache.hub == url);
            let Some(cache) = cached else {
                return Err(format!(
                    "Could not read the keys of the hub at {url} ({err}), and {} holds none of it: the players cannot be checked",
                    path.display()
                ));
            };
            warn!(
                "Could not reach the hub at {url} ({err}): using its keys of {}",
                path.display()
            );
            cache.keys
        }
    };
    let keys = verifying_keys(&keys);
    if keys.is_empty() {
        return Err(format!("The hub at {url} has no valid key"));
    }
    info!("Players join with their account of the hub at {url}");
    Ok(HubTrust {
        url,
        addresses,
        keys,
        revoked: Arc::new(RwLock::new(HashSet::new())),
    })
}

fn fetch_keys(url: &str) -> Result<Vec<HubKey>, String> {
    let known: WellKnown = agent()
        .get(format!("{url}/.well-known/rustcraft-hub"))
        .call()
        .and_then(|mut response| response.body_mut().read_json())
        .map_err(|err| err.to_string())?;
    // Only the valid keys are kept, in the file too
    let keys: Vec<HubKey> = known
        .keys
        .into_iter()
        .filter(|key| !verifying_keys(std::slice::from_ref(key)).is_empty())
        .collect();
    if keys.is_empty() {
        return Err("its well-known document has no valid key".into());
    }
    Ok(keys)
}

/// The keys of the hub that are 32 bytes of hex and valid points, with their ids.
fn verifying_keys(keys: &[HubKey]) -> Vec<(u8, VerifyingKey)> {
    keys.iter()
        .filter_map(|key| {
            let bytes = key_from_hex(&key.public_key)?;
            match VerifyingKey::from_bytes(&bytes) {
                Ok(verifying) => Some((key.id, verifying)),
                Err(_) => {
                    warn!("Ignoring the key {} of the hub: not a valid key", key.id);
                    None
                }
            }
        })
        .collect()
}

/// The account named `name` on the hub at `url`: `None` when the hub does not know it.
pub fn fetch_profile(url: &str, name: &str) -> Result<Option<Profile>, String> {
    let answer = agent()
        .get(format!("{url}/v1/profiles"))
        .query("name", name)
        .call();
    match answer {
        Ok(mut response) => response
            .body_mut()
            .read_json()
            .map(Some)
            .map_err(|err| err.to_string()),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

/// The accounts of `names` on the hub at `url`, for the `--op` option: an error naming the first
/// that the hub does not know, or when it cannot be reached.
pub fn resolve_names(url: &str, names: &[String]) -> Result<Vec<Entry>, String> {
    names
        .iter()
        .map(|name| match fetch_profile(url, name) {
            Ok(Some(profile)) => Ok(Entry::account(profile.id, profile.username)),
            Ok(None) => Err(format!(
                "The hub at {url} does not know a player named {name}"
            )),
            Err(err) => Err(format!("Could not ask the hub at {url} for {name}: {err}")),
        })
        .collect()
}

/// Reads the revoked certificates of the hub of `trust` now, then in a thread of its own for
/// the life of the process: every hour, or every 5 minutes after a failed read until one
/// succeeds. A failed read keeps the list of the last one.
pub fn watch_revocations(trust: &HubTrust) {
    let (url, revoked) = (trust.url.clone(), trust.revoked.clone());
    let mut read = refresh_revocations(&url, &revoked);
    std::thread::spawn(move || loop {
        std::thread::sleep(if read {
            REVOCATIONS_EVERY
        } else {
            REVOCATIONS_RETRY
        });
        read = refresh_revocations(&url, &revoked);
    });
}

/// Whether the list could be read.
fn refresh_revocations(url: &str, revoked: &RwLock<HashSet<Uuid>>) -> bool {
    let answer: Result<Revoked, _> = agent()
        .get(format!("{url}/v1/revoked"))
        .call()
        .and_then(|mut response| response.body_mut().read_json());
    match answer {
        Ok(answer) => {
            *revoked.write().unwrap_or_else(PoisonError::into_inner) =
                answer.ids.into_iter().collect();
            true
        }
        Err(err) => {
            warn!("Could not read the revoked certificates of the hub at {url}: {err}");
            false
        }
    }
}

/// What a hosted world needs to read its members from the hub: its hub, its id and the token
/// that proves it is that world. The token is never shown.
#[derive(Clone)]
pub struct RealmLink {
    url: String,
    id: Uuid,
    token: String,
}

impl RealmLink {
    pub fn new(url: &str, id: Uuid, token: String) -> Self {
        Self {
            url: hub_base(url).to_string(),
            id,
            token,
        }
    }
}

impl std::fmt::Debug for RealmLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RealmLink")
            .field("url", &self.url)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// What the hub told a hosted world after its first read.
// one a minute at most: a config is not worth a box
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum RealmEvent {
    /// The members now.
    Config(RealmConfig),
    /// The hub no longer knows this world or its token: it was deleted, or the token renewed.
    Gone,
}

/// The members of a hosted world, read at start, and what the hub tells after.
#[derive(Debug)]
pub struct RealmWatch {
    pub initial: RealmConfig,
    pub events: Receiver<RealmEvent>,
    /// The world's link to its hub, for the calls of a realm of the official network.
    pub link: RealmLink,
}

/// Why the config of a hosted world could not be read: `Gone` when the hub refuses the token
/// or does not know the world.
#[derive(Debug, PartialEq)]
enum RealmError {
    Gone,
    Failed(String),
}

fn fetch_realm_config(link: &RealmLink) -> Result<RealmConfig, RealmError> {
    let answer = agent()
        .get(format!("{}/v1/realms/{}/config", link.url, link.id))
        .header(
            "Authorization",
            format!("{REALM_AUTH_SCHEME} {}", link.token),
        )
        .call();
    match answer {
        Ok(mut response) => response
            .body_mut()
            .read_json()
            .map_err(|err| RealmError::Failed(err.to_string())),
        Err(ureq::Error::StatusCode(401 | 404)) => Err(RealmError::Gone),
        Err(err) => Err(RealmError::Failed(err.to_string())),
    }
}

/// Reads the members of the hosted world `link` now, an error when the hub does not give them,
/// then every `every` in a thread of its own, which tells what it reads: a failed read keeps
/// the last members and is only logged, and a hub that no longer knows the world is told once
/// (`RealmEvent::Gone`) before the thread ends, as it does when nobody listens any more.
pub fn watch_realm(link: RealmLink, every: Duration) -> Result<RealmWatch, String> {
    let initial = fetch_realm_config(&link).map_err(|err| match err {
        RealmError::Gone => format!(
            "The hub at {} refuses the token of the hosted world {}, or does not know it",
            link.url, link.id
        ),
        RealmError::Failed(err) => format!(
            "Could not read the members of the hosted world {} from the hub at {}: {err}",
            link.id, link.url
        ),
    })?;
    let (sender, events) = channel();
    let watched = link.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(every);
        let event = match fetch_realm_config(&link) {
            Ok(config) => RealmEvent::Config(config),
            Err(RealmError::Gone) => RealmEvent::Gone,
            Err(RealmError::Failed(err)) => {
                warn!(
                    "Could not read the members of the hosted world from the hub at {}, keeping the last ones: {err}",
                    link.url
                );
                continue;
            }
        };
        let gone = matches!(event, RealmEvent::Gone);
        if sender.send(event).is_err() || gone {
            return;
        }
    });
    Ok(RealmWatch {
        initial,
        events,
        link: watched,
    })
}

/// How the hub answered a report.
#[derive(Debug, PartialEq)]
pub enum ReportOutcome {
    Sent,
    /// The reporter sent too many reports lately.
    TooMany,
    Failed(String),
}

/// Sends a player's report to the hub of the realm of the official network `link`
/// (`POST /v1/network/reports`). It blocks for as long as the call: never from a tick.
pub fn send_report(link: &RealmLink, report: &ReportRequest) -> ReportOutcome {
    let answer = agent()
        .post(format!("{}/v1/network/reports", link.url))
        .header(
            "Authorization",
            format!("{REALM_AUTH_SCHEME} {}", link.token),
        )
        .send_json(report);
    match answer {
        Ok(_) => ReportOutcome::Sent,
        Err(ureq::Error::StatusCode(429)) => ReportOutcome::TooMany,
        Err(err) => ReportOutcome::Failed(err.to_string()),
    }
}

/// How the hub answered a request for a place (`POST /v1/network/queue`, `/lobby`).
#[derive(Debug, PartialEq)]
pub enum PlaceAnswer {
    /// Where the player goes, with its connect token.
    Address(RealmAddress),
    /// An instance starts: ask again in a few seconds.
    Starting,
    /// Every instance is playing or full, and no other can start.
    Full,
    /// The player is in a group led by someone else, who alone takes the group into a game.
    NotLeader(String),
    Failed(String),
}

/// How the hub answered the results of a round (`POST /v1/network/results`).
#[derive(Debug, PartialEq)]
pub enum ResultsAnswer {
    /// Taken: the coins credited. Results the hub already had (409 `already_reported`) are taken
    /// too, with nothing credited this time.
    Credited(Vec<Credit>),
    /// The hub could not be reached, or failed: worth sending again.
    Retry(String),
    /// The hub refused them.
    Refused(String),
}

/// An agent that hands over the answers of every status, for the calls of the network, whose
/// errors have a body that tells them apart (`full` from `updating`).
fn network_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .into()
}

/// The status of a network call that went through, and its body; why not.
fn network_call(
    request: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(u16, String), String> {
    let mut response = request.map_err(|err| err.to_string())?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| err.to_string())?;
    Ok((status, body))
}

/// The reason of an error of the hub: its message, or the status.
fn error_text(status: u16, body: &str) -> (Option<ErrorCode>, String) {
    match serde_json::from_str::<ErrorBody>(body) {
        Ok(error) => (Some(error.error), error.message),
        Err(_) => (None, format!("the hub answered {status}")),
    }
}

fn realm_auth(link: &RealmLink) -> String {
    format!("{REALM_AUTH_SCHEME} {}", link.token)
}

/// Sends the hub of the realm `link` a gzipped `ServerBatch` of telemetry
/// (`POST /v1/telemetry/server-batches`): the status of its answer, none when the call did not go
/// through, and the wait its `Retry-After` asks for. It blocks for as long as the call.
pub fn send_telemetry(link: &RealmLink, gzipped: Vec<u8>) -> (Option<u16>, Option<Duration>) {
    let answer = network_agent()
        .post(format!("{}/v1/telemetry/server-batches", link.url))
        .header("Authorization", realm_auth(link))
        .header("Content-Type", "application/json")
        .header("Content-Encoding", "gzip")
        .send(&gzipped[..]);
    match answer {
        Ok(response) => {
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse().ok())
                .map(Duration::from_secs);
            (Some(response.status().as_u16()), retry_after)
        }
        Err(_) => (None, None),
    }
}

/// Asks the hub of the realm `link` for a place for an account: in an instance of `game`
/// (`POST /v1/network/queue`), or in a lobby when `game` is none (`/lobby`). It blocks for as
/// long as the call: never from a tick.
pub fn request_place(link: &RealmLink, account: Uuid, game: Option<&str>) -> PlaceAnswer {
    let agent = network_agent();
    let request = match game {
        Some(game) => agent
            .post(format!("{}/v1/network/queue", link.url))
            .header("Authorization", realm_auth(link))
            .send_json(QueueRequest {
                account,
                game: game.to_string(),
            }),
        None => agent
            .post(format!("{}/v1/network/lobby", link.url))
            .header("Authorization", realm_auth(link))
            .send_json(LobbyRequest { account }),
    };
    let (status, body) = match network_call(request) {
        Ok(answer) => answer,
        Err(err) => return PlaceAnswer::Failed(err),
    };
    match status {
        200..=299 => match serde_json::from_str::<NetworkPlace>(&body) {
            Ok(NetworkPlace::Address(address)) => PlaceAnswer::Address(address),
            Ok(NetworkPlace::Pending { .. }) => PlaceAnswer::Starting,
            Err(err) => PlaceAnswer::Failed(format!("the hub's answer is not a place: {err}")),
        },
        _ => match error_text(status, &body) {
            (Some(ErrorCode::Full), _) => PlaceAnswer::Full,
            (Some(ErrorCode::NotLeader), message) => PlaceAnswer::NotLeader(message),
            (_, message) => PlaceAnswer::Failed(message),
        },
    }
}

/// Tells the hub the phase of the game instance `link`, its players and the most its round
/// takes (`PUT /v1/network/phase`). It blocks for as long as the call.
pub fn send_phase(link: &RealmLink, request: &PhaseRequest) -> Result<(), String> {
    let request = network_agent()
        .put(format!("{}/v1/network/phase", link.url))
        .header("Authorization", realm_auth(link))
        .send_json(request);
    match network_call(request)? {
        (200..=299, _) => Ok(()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// Sends the results of the round of the game instance `link` (`POST /v1/network/results`). It
/// blocks for as long as the call.
pub fn send_results(link: &RealmLink, results: &ResultsRequest) -> ResultsAnswer {
    let request = network_agent()
        .post(format!("{}/v1/network/results", link.url))
        .header("Authorization", realm_auth(link))
        .send_json(results);
    let (status, body) = match network_call(request) {
        Ok(answer) => answer,
        Err(err) => return ResultsAnswer::Retry(err),
    };
    match status {
        200..=299 => match serde_json::from_str::<ResultsResponse>(&body) {
            Ok(answer) => ResultsAnswer::Credited(answer.credited),
            // taken all the same
            Err(_) => ResultsAnswer::Credited(Vec::new()),
        },
        409 => ResultsAnswer::Credited(Vec::new()),
        500..=599 => ResultsAnswer::Retry(error_text(status, &body).1),
        _ => ResultsAnswer::Refused(error_text(status, &body).1),
    }
}

/// The network profile of `account` (`GET /v1/network/profiles/{account}`). It blocks for as long
/// as the call.
pub fn network_profile(link: &RealmLink, account: Uuid) -> Result<NetworkProfile, String> {
    let request = network_agent()
        .get(format!("{}/v1/network/profiles/{account}", link.url))
        .header("Authorization", realm_auth(link))
        .call();
    match network_call(request)? {
        (200..=299, body) => serde_json::from_str(&body).map_err(|err| err.to_string()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// The Hall of Records of the network (`GET /v1/network/hall`): the holder of the record of each
/// game, and the crowned. It blocks for as long as the call.
pub fn network_hall(link: &RealmLink) -> Result<HallView, String> {
    let request = network_agent()
        .get(format!("{}/v1/network/hall", link.url))
        .header("Authorization", realm_auth(link))
        .call();
    match network_call(request)? {
        (200..=299, body) => serde_json::from_str(&body).map_err(|err| err.to_string()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// The games of the network's catalogue (`GET /v1/network/games`). It blocks for as long as the
/// call.
pub fn network_games(link: &RealmLink) -> Result<Vec<NetworkGameInfo>, String> {
    let request = network_agent()
        .get(format!("{}/v1/network/games", link.url))
        .header("Authorization", realm_auth(link))
        .call();
    match network_call(request)? {
        (200..=299, body) => serde_json::from_str(&body).map_err(|err| err.to_string()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// Tells the hub that `accounts` are connected to the server of the network `link`, and no
/// other (`PUT /v1/network/parties`): what each must learn of its group. It blocks for as long
/// as the call.
pub fn party_presence(
    link: &RealmLink,
    accounts: Vec<Uuid>,
) -> Result<PartyPresenceResponse, String> {
    let request = network_agent()
        .put(format!("{}/v1/network/parties", link.url))
        .header("Authorization", realm_auth(link))
        .send_json(PartyPresence { accounts });
    match network_call(request)? {
        (200..=299, body) => serde_json::from_str(&body).map_err(|err| err.to_string()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// Tells the hub that `habitants` are the personas the server of the network `link` runs now
/// (`PUT /v1/network/habitants`), and reads its policy for them. It blocks for as long as the
/// call.
pub fn report_habitants(link: &RealmLink, habitants: Vec<u32>) -> Result<HabitantsPolicy, String> {
    let request = network_agent()
        .put(format!("{}/v1/network/habitants", link.url))
        .header("Authorization", realm_auth(link))
        .send_json(HabitantsReport { habitants });
    match network_call(request)? {
        (200..=299, body) => serde_json::from_str(&body).map_err(|err| err.to_string()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// Tells the hub that `accounts` are the players connected to the hosted world `link` now, and
/// no other (`PUT /v1/realms/<id>/players`), for the web admin's Realms page. It blocks for as
/// long as the call: never from a tick.
pub fn realm_players(link: &RealmLink, accounts: Vec<Uuid>) -> Result<(), String> {
    let request = network_agent()
        .put(format!("{}/v1/realms/{}/players", link.url, link.id))
        .header("Authorization", realm_auth(link))
        .send_json(PartyPresence { accounts });
    match network_call(request)? {
        (200..=299, _) => Ok(()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// Tells the hub of the server of the network `link` that it showed the warnings `ids` of its
/// config to their players (`POST /v1/network/warnings/delivered`). It blocks for as long as the
/// call: never from a tick.
pub fn warnings_delivered(link: &RealmLink, ids: Vec<i64>) -> Result<(), String> {
    let request = network_agent()
        .post(format!("{}/v1/network/warnings/delivered", link.url))
        .header("Authorization", realm_auth(link))
        .send_json(WarningsDelivered { ids });
    match network_call(request)? {
        (200..=299, _) => Ok(()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// Runs the `/party` of `account` on the hub of the server of the network `link` (`POST
/// /v1/network/parties/command`): the lines to tell it. It blocks for as long as the call.
pub fn party_command(
    link: &RealmLink,
    account: Uuid,
    command: PartyCommand,
) -> Result<Vec<PartyText>, String> {
    let request = network_agent()
        .post(format!("{}/v1/network/parties/command", link.url))
        .header("Authorization", realm_auth(link))
        .send_json(PartyCommandRequest { account, command });
    match network_call(request)? {
        (200..=299, body) => serde_json::from_str::<PartyCommandResponse>(&body)
            .map(|answer| answer.lines)
            .map_err(|err| err.to_string()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// Does what `account` asks of the Workshop on the hub of the server of the network `link`
/// (`POST /v1/network/workshop`): the Workshop as the player sees it after. It blocks for as long
/// as the call.
pub fn network_workshop(
    link: &RealmLink,
    account: Uuid,
    action: WorkshopAction,
) -> Result<WorkshopView, String> {
    let request = network_agent()
        .post(format!("{}/v1/network/workshop", link.url))
        .header("Authorization", realm_auth(link))
        .send_json(WorkshopRequest { account, action });
    match network_call(request)? {
        (200..=299, body) => serde_json::from_str(&body).map_err(|err| err.to_string()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// Keeps a run of `account` on `course` with its ghost on the hub of the game instance `link`
/// (`PUT /v1/network/ghosts/{course}/{account}`): whether it is the account's best and the
/// course's record now. It blocks for as long as the call.
pub fn save_ghost(
    link: &RealmLink,
    course: &str,
    account: Uuid,
    upload: &GhostUpload,
) -> Result<GhostSaved, String> {
    let request = network_agent()
        .put(format!("{}/v1/network/ghosts/{course}/{account}", link.url))
        .header("Authorization", realm_auth(link))
        .send_json(upload);
    match network_call(request)? {
        (200..=299, body) => serde_json::from_str(&body).map_err(|err| err.to_string()),
        (status, body) => Err(error_text(status, &body).1),
    }
}

/// The best run of `account` on `course` of the game of the instance `link`, or the record of
/// the course for none (`GET /v1/network/ghosts/{course}/{account|record}`); none when the hub
/// has none. It blocks for as long as the call.
pub fn load_ghost(
    link: &RealmLink,
    course: &str,
    account: Option<Uuid>,
) -> Result<Option<GhostRun>, String> {
    let whose = account.map_or_else(|| "record".to_string(), |account| account.to_string());
    let request = network_agent()
        .get(format!("{}/v1/network/ghosts/{course}/{whose}", link.url))
        .header("Authorization", realm_auth(link))
        .call();
    match network_call(request)? {
        (200..=299, body) => serde_json::from_str(&body)
            .map(Some)
            .map_err(|err| err.to_string()),
        (404, _) => Ok(None),
        (status, body) => Err(error_text(status, &body).1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustcraft_protocol::identity::key_to_hex;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::channel;

    /// A hub that answers each of its first connections with the next of `bodies` (JSON, 200).
    fn hub(bodies: Vec<String>) -> String {
        hub_answering(bodies.into_iter().map(|body| ("200 OK", body)).collect())
    }

    /// A hub that answers each of its first connections with the next of `answers`: a status
    /// line and a JSON body.
    fn hub_answering(answers: Vec<(&'static str, String)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let response = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        url
    }

    /// A URL where nothing answers.
    const NOWHERE: &str = "http://127.0.0.1:1";

    fn key() -> VerifyingKey {
        ed25519_dalek::SigningKey::from_bytes(&[5; 32]).verifying_key()
    }

    fn well_known() -> String {
        format!(
            r#"{{"name":"Test","url":"https://hub.example","api_version":1,"keys":[{{"id":1,"public_key":"{}"}}],"protocol_id":1}}"#,
            key_to_hex(&key().to_bytes())
        )
    }

    #[test]
    fn the_keys_of_the_hub_are_kept_for_when_it_cannot_be_reached() {
        let dir = tempfile::tempdir().unwrap();
        let url = hub(vec![well_known()]);
        let trust = hub_trust(&format!("{url}/"), vec![], dir.path()).unwrap();
        assert_eq!(trust.url, url);
        assert_eq!(trust.keys, vec![(1, key())]);
        assert!(dir.path().join(HUB_KEYS_FILE).is_file());

        // the hub is gone: the keys come from the file
        let cache = std::fs::read_to_string(dir.path().join(HUB_KEYS_FILE)).unwrap();
        std::fs::write(dir.path().join(HUB_KEYS_FILE), cache.replace(&url, NOWHERE)).unwrap();
        let trust = hub_trust(NOWHERE, vec![], dir.path()).unwrap();
        assert_eq!(trust.keys, vec![(1, key())]);
    }

    #[test]
    fn only_valid_keys_are_kept_and_a_hub_without_any_is_not_trusted() {
        let dir = tempfile::tempdir().unwrap();
        let mixed = well_known().replace(
            r#"}],"protocol_id""#,
            r#"},{"id":2,"public_key":"zz"}],"protocol_id""#,
        );
        let trust = hub_trust(&hub(vec![mixed]), vec![], dir.path()).unwrap();
        assert_eq!(trust.keys, vec![(1, key())]);
        let cache = std::fs::read_to_string(dir.path().join(HUB_KEYS_FILE)).unwrap();
        assert!(!cache.contains("zz"), "{cache}");

        let empty = tempfile::tempdir().unwrap();
        let invalid = well_known().replace(&key_to_hex(&key().to_bytes()), "zz");
        assert!(hub_trust(&hub(vec![invalid]), vec![], empty.path()).is_err());
        assert!(!empty.path().join(HUB_KEYS_FILE).exists());
    }

    #[test]
    fn a_server_without_its_hub_nor_its_keys_does_not_start() {
        let dir = tempfile::tempdir().unwrap();
        assert!(hub_trust(NOWHERE, vec![], dir.path()).is_err());
        // the keys of another hub are not trusted
        let cache = CachedKeys {
            hub: "https://other.example".into(),
            keys: vec![HubKey {
                id: 1,
                public_key: key_to_hex(&key().to_bytes()),
            }],
        };
        let text = ron::ser::to_string(&cache).unwrap();
        std::fs::write(dir.path().join(HUB_KEYS_FILE), text).unwrap();
        assert!(hub_trust(NOWHERE, vec![], dir.path()).is_err());
    }

    #[test]
    fn the_revoked_certificates_are_read_and_kept_when_the_hub_fails() {
        let id = Uuid::from_u128(9);
        let url = hub(vec![format!(r#"{{"ids":["{id}"]}}"#), "broken".into()]);
        let revoked = RwLock::new(HashSet::new());
        assert!(refresh_revocations(&url, &revoked));
        assert!(revoked.read().unwrap().contains(&id));
        assert!(!refresh_revocations(&url, &revoked));
        assert!(revoked.read().unwrap().contains(&id));
        assert!(!refresh_revocations(NOWHERE, &revoked));
        assert!(revoked.read().unwrap().contains(&id));
    }

    #[test]
    fn the_account_of_a_name_is_asked_to_the_hub() {
        let id = Uuid::from_u128(9);
        let url = hub_answering(vec![
            ("200 OK", format!(r#"{{"id":"{id}","username":"Bob"}}"#)),
            ("404 Not Found", r#"{"error":"not_found"}"#.into()),
            ("500 Internal Server Error", "{}".into()),
        ]);
        let profile = fetch_profile(&url, "bob").unwrap().unwrap();
        assert_eq!((profile.id, profile.username.as_str()), (id, "Bob"));
        assert_eq!(fetch_profile(&url, "nobody"), Ok(None));
        assert!(fetch_profile(&url, "bob").is_err());
        assert!(fetch_profile(NOWHERE, "bob").is_err());
    }

    #[test]
    fn the_names_of_the_operators_are_all_accounts_of_the_hub_or_an_error() {
        let id = Uuid::from_u128(9);
        let known = || ("200 OK", format!(r#"{{"id":"{id}","username":"Bob"}}"#));
        let unknown = || ("404 Not Found", "{}".to_string());
        let names = ["bob".to_string(), "eve".to_string()];
        let url = hub_answering(vec![known(), known()]);
        let entries = resolve_names(&url, &names).unwrap();
        assert_eq!(
            entries,
            [Entry::account(id, "Bob"), Entry::account(id, "Bob")]
        );
        let url = hub_answering(vec![known(), unknown()]);
        let err = resolve_names(&url, &names).unwrap_err();
        assert!(err.contains("does not know a player named eve"), "{err}");
        assert!(resolve_names(NOWHERE, &names).is_err());
    }
    /// A hub like `hub_answering`, that also hands over the text of each request it gets.
    fn hub_recording(
        answers: Vec<(&'static str, String)>,
    ) -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (sender, requests) = channel();
        std::thread::spawn(move || {
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let read = stream.read(&mut request).unwrap_or(0);
                let _ = sender.send(String::from_utf8_lossy(&request[..read]).into_owned());
                let response = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        (url, requests)
    }

    const REALM: Uuid = Uuid::from_u128(0x7ea1);

    fn config_json(members: &[(&str, &str)]) -> String {
        let members: Vec<String> = members
            .iter()
            .enumerate()
            .map(|(n, (name, role))| {
                format!(
                    r#"{{"id":"{}","username":"{name}","role":"{role}"}}"#,
                    Uuid::from_u128(n as u128 + 1)
                )
            })
            .collect();
        format!(
            r#"{{"members":[{}],"owner":{{"id":"{}","username":"Owner"}}}}"#,
            members.join(","),
            Uuid::from_u128(99)
        )
    }

    fn link(url: &str) -> RealmLink {
        RealmLink::new(&format!("{url}/"), REALM, "s3cret-token".into())
    }

    #[test]
    fn a_hosted_world_puts_its_players_with_its_token() {
        let (url, requests) = hub_recording(vec![
            ("204 No Content", String::new()),
            (
                "401 Unauthorized",
                r#"{"error":"unauthorized","message":"This is not the world's token."}"#.into(),
            ),
        ]);
        let players = vec![Uuid::from_u128(1), Uuid::from_u128(2)];
        assert_eq!(realm_players(&link(&url), players), Ok(()));
        let request = requests.recv().unwrap();
        assert!(
            request.starts_with(&format!("PUT /v1/realms/{REALM}/players HTTP/1.1")),
            "{request}"
        );
        assert!(
            request
                .to_lowercase()
                .contains("authorization: realm s3cret-token\r\n"),
            "{request}"
        );
        // the body may come in a later read than the head: its type tells it is JSON
        assert!(
            request
                .to_lowercase()
                .contains("content-type: application/json"),
            "{request}"
        );
        assert_eq!(
            realm_players(&link(&url), Vec::new()),
            Err("This is not the world's token.".into())
        );
    }

    #[test]
    fn the_habitants_are_told_with_the_realm_token_and_the_policy_kept() {
        use crate::mods::{NetworkHandle, NetworkInstance};
        let policy = r#"{"enabled":false,"population_factor":0.5,"excluded":[7]}"#;
        let (url, requests) = hub_recording(vec![("200 OK", policy.into())]);
        let handle = NetworkHandle::new(
            link(&url),
            NetworkInstance::Game("floor".into()),
            Duration::from_millis(10),
        );
        // the default until the hub answered: none, unless the server allows them
        assert!(!handle.habitants_policy().enabled);
        handle.set_habitants_default(true);
        assert_eq!(handle.habitants_policy(), HabitantsPolicy::default());
        handle.report_habitants(vec![4, 2, 2]);
        let request = requests.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(
            request.starts_with("PUT /v1/network/habitants HTTP/1.1"),
            "{request}"
        );
        assert!(
            request
                .to_lowercase()
                .contains("authorization: realm s3cret-token\r\n"),
            "{request}"
        );
        let asked = std::time::Instant::now();
        while handle.habitants_policy().enabled && asked.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            handle.habitants_policy(),
            HabitantsPolicy {
                enabled: false,
                population_factor: 0.5,
                excluded: vec![7],
            }
        );
        // the hub's answer has the last word
        handle.set_habitants_default(true);
        assert!(!handle.habitants_policy().enabled);
        assert!(report_habitants(&link(NOWHERE), vec![1]).is_err());
    }

    #[test]
    fn a_report_is_posted_with_the_realm_token_and_too_many_told_apart() {
        let (url, requests) = hub_recording(vec![
            ("201 Created", String::new()),
            (
                "429 Too Many Requests",
                r#"{"error":"rate_limited","message":"m"}"#.into(),
            ),
            ("500 Internal Server Error", String::new()),
        ]);
        let report = ReportRequest {
            reporter: Uuid::from_u128(1),
            reported: Uuid::from_u128(2),
            reason: "spam".into(),
            chat: Some(vec![rustcraft_protocol::api::ReportChatLine {
                author: "Sam".into(),
                text: "hello".into(),
                at_ms: 7,
            }]),
        };
        assert_eq!(send_report(&link(&url), &report), ReportOutcome::Sent);
        let request = requests.recv().unwrap();

        assert!(
            request.starts_with("POST /v1/network/reports HTTP/1.1"),
            "{request}"
        );
        assert!(
            request
                .to_lowercase()
                .contains("authorization: realm s3cret-token\r\n"),
            "{request}"
        );
        assert_eq!(send_report(&link(&url), &report), ReportOutcome::TooMany);
        assert!(matches!(
            send_report(&link(&url), &report),
            ReportOutcome::Failed(_)
        ));
    }

    #[test]
    fn a_hosted_world_asks_its_members_with_its_token() {
        let (url, requests) = hub_recording(vec![(
            "200 OK",
            config_json(&[("Bob", "operator"), ("Cy", "member")]),
        )]);
        let watch = watch_realm(link(&url), Duration::from_secs(3600)).unwrap();
        let request = requests.recv().unwrap();
        assert!(
            request.starts_with(&format!("GET /v1/realms/{REALM}/config HTTP/1.1")),
            "{request}"
        );
        assert!(
            request
                .to_lowercase()
                .contains("authorization: realm s3cret-token\r\n"),
            "{request}"
        );
        let members: Vec<_> = watch
            .initial
            .members
            .iter()
            .map(|m| (m.username.as_str(), m.role))
            .collect();
        assert_eq!(
            members,
            [
                ("Bob", rustcraft_protocol::api::MemberRole::Operator),
                ("Cy", rustcraft_protocol::api::MemberRole::Member)
            ]
        );
        assert_eq!(watch.initial.owner.as_ref().unwrap().username, "Owner");
    }

    #[test]
    fn a_hosted_world_does_not_start_without_its_members() {
        for answer in [
            ("401 Unauthorized", "{}".to_string()),
            ("404 Not Found", "{}".to_string()),
            ("500 Internal Server Error", "{}".to_string()),
            ("200 OK", "broken".to_string()),
        ] {
            let url = hub_answering(vec![answer]);
            assert!(watch_realm(link(&url), Duration::from_secs(3600)).is_err());
        }
        assert!(watch_realm(link(NOWHERE), Duration::from_secs(3600)).is_err());
    }

    #[test]
    fn a_failed_poll_keeps_the_members_and_a_refused_token_ends_the_watch() {
        let url = hub_answering(vec![
            ("200 OK", config_json(&[("Bob", "member")])),
            ("500 Internal Server Error", "{}".into()),
            ("200 OK", config_json(&[])),
            ("401 Unauthorized", "{}".into()),
        ]);
        let watch = watch_realm(link(&url), Duration::from_millis(20)).unwrap();
        // the failed poll sends nothing: the next event is the empty list of the third
        let Ok(RealmEvent::Config(config)) = watch.events.recv_timeout(Duration::from_secs(10))
        else {
            panic!("expected the members");
        };
        assert!(config.members.is_empty());
        assert!(matches!(
            watch.events.recv_timeout(Duration::from_secs(10)),
            Ok(RealmEvent::Gone)
        ));
        // the thread ended: nothing more comes
        assert!(watch.events.recv_timeout(Duration::from_secs(10)).is_err());
    }

    #[test]
    fn the_token_of_a_hosted_world_is_not_shown() {
        let shown = format!("{:?}", link("https://hub.example"));
        assert!(!shown.contains("s3cret-token"), "{shown}");
    }
}
