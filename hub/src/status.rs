//! `GET /v1/status`: the public state of the official server, which rustcraft.dev shows. It wakes
//! nothing (it only reads the database: never `network::lobby`, which starts a lobby), asks for
//! no session, and is kept [`CACHE_FOR`] by the hub and by whoever reads it. A page of another
//! site may read it when its origin is one of `--status-origins`.

use std::time::{Duration, Instant};

use axum::{
    extract::State,
    http::{
        header::{ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, ORIGIN, VARY},
        HeaderMap, HeaderValue,
    },
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use rustcraft_protocol::season::WEEKS;
use serde::Serialize;
use tokio::sync::Mutex;

use crate::{error::AppError, network::seasons, AppState};

/// How long the status is kept.
pub const CACHE_FOR: Duration = Duration::from_secs(30);
/// The default of `--status-origins`.
pub const DEFAULT_ORIGINS: &str = "https://rustcraft.dev";

/// The origins allowed to read the status, and the status kept.
pub struct PublicStatus {
    origins: Vec<String>,
    cache: Mutex<Option<(Instant, Status)>>,
}

impl Default for PublicStatus {
    fn default() -> Self {
        Self::new([DEFAULT_ORIGINS.to_owned()])
    }
}

impl PublicStatus {
    /// `origins` as a browser sends them: `https://rustcraft.dev`, without a trailing `/`.
    pub fn new(origins: impl IntoIterator<Item = String>) -> Self {
        Self {
            origins: origins
                .into_iter()
                .map(|origin| origin.trim().trim_end_matches('/').to_ascii_lowercase())
                .filter(|origin| !origin.is_empty())
                .collect(),
            cache: Mutex::new(None),
        }
    }

    fn allows(&self, origin: &[u8]) -> bool {
        self.origins
            .iter()
            .any(|allowed| allowed.as_bytes().eq_ignore_ascii_case(origin))
    }
}

/// The lobby of the official server: none running nor starting, one starting, one open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LobbyState {
    Asleep,
    Starting,
    Open,
}

#[derive(Clone, Debug, Serialize)]
pub struct NetworkNow {
    pub lobby: LobbyState,
    /// The players of the lobbies and of the games under way: humans only, never the habitants
    /// (`crate::habitants`), as the live feed and the web admin's figures.
    pub players: u32,
    /// The game instances under way.
    pub games: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Featured {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SeasonNow {
    pub number: u32,
    pub week: u32,
    pub weeks: u32,
    pub featured: Featured,
}

/// The protocol of the official server: the hub's, since the hub restarts on any change of
/// `crates/protocol` (`deploy/systemd/rustcraft-update.sh`). The launcher runs the build that
/// speaks it.
#[derive(Clone, Debug, Serialize)]
pub struct ProtocolNow {
    pub id: u64,
    /// `0x` and 16 hexadecimal digits, as `cargo xtask protocol --print` writes it.
    pub hash: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct VersionNow {
    /// The commit the machine runs ([`AppState::deployed_commit`]).
    pub commit: String,
    pub protocol: ProtocolNow,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub network: NetworkNow,
    /// The season running, none between seasons.
    pub season: Option<SeasonNow>,
    pub version: VersionNow,
}

/// The version the official server runs.
pub fn version_now(state: &AppState) -> VersionNow {
    VersionNow {
        commit: state.deployed_commit(),
        protocol: ProtocolNow {
            id: rustcraft_protocol::PROTOCOL_ID,
            hash: format!("{:#018x}", rustcraft_protocol::PROTOCOL_HASH),
        },
    }
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/v1/status", get(status))
}

/// The lobby's state, the players and the games under way, from the realms' rows alone.
pub async fn network_now(state: &AppState) -> Result<NetworkNow, sqlx::Error> {
    let (open, starting, players, games): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE kind = 'lobby' AND state = 'running'), \
             count(*) FILTER (WHERE kind = 'lobby' AND state = 'starting'), \
             COALESCE(sum(players) FILTER (WHERE kind <> 'hosted'), 0)::bigint, \
             count(*) FILTER (WHERE kind = 'game') \
         FROM realms WHERE state IN ('starting', 'running')",
    )
    .fetch_one(&state.db)
    .await?;
    let count = |n: i64| u32::try_from(n).unwrap_or(0);
    Ok(NetworkNow {
        lobby: match (open, starting) {
            (1.., _) => LobbyState::Open,
            (_, 1..) => LobbyState::Starting,
            _ => LobbyState::Asleep,
        },
        players: count(players),
        games: count(games),
    })
}

async fn read(state: &AppState) -> Result<Status, sqlx::Error> {
    let catalogue = &state.realms.games.get();
    let network = network_now(state).await?;
    let mut conn = state.db.acquire().await?;
    let season = seasons::this_week(&mut conn, catalogue)
        .await?
        .and_then(|week| {
            let game = catalogue.game(&week.featured)?;
            Some(SeasonNow {
                number: week.number,
                week: week.week,
                weeks: WEEKS,
                featured: Featured {
                    id: game.id.clone(),
                    name: game.name.clone(),
                },
            })
        });
    Ok(Status {
        network,
        season,
        version: version_now(state),
    })
}

/// The status, read again once [`CACHE_FOR`] has passed.
pub async fn current(state: &AppState) -> Result<Status, sqlx::Error> {
    let mut cache = state.status.cache.lock().await;
    if let Some((at, status)) = &*cache {
        if at.elapsed() < CACHE_FOR {
            return Ok(status.clone());
        }
    }
    let status = read(state).await?;
    *cache = Some((Instant::now(), status.clone()));
    Ok(status)
}

async fn status(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, AppError> {
    let status = current(&state).await?;
    let mut response = Json(status).into_response();
    let out = response.headers_mut();
    out.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=30"),
    );
    out.insert(VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = headers.get(ORIGIN) {
        if state.status.allows(origin.as_bytes()) {
            out.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
        }
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_origins_given_may_read_it() {
        let status = PublicStatus::new([
            "https://rustcraft.dev/".to_owned(),
            " https://Beta.Rustcraft.dev ".to_owned(),
            String::new(),
        ]);
        assert!(status.allows(b"https://rustcraft.dev"));
        assert!(status.allows(b"https://RUSTCRAFT.dev"));
        assert!(status.allows(b"https://beta.rustcraft.dev"));
        assert!(!status.allows(b"https://evil.example"));
        assert!(!status.allows(b"null"));
        assert!(!status.allows(b""));
    }
}
