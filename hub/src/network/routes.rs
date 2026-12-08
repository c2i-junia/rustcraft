//! The routes of the official network: for the game client, on its session; for the network's
//! servers, on their realm token (`Authorization: Realm <token>`), which names the realm.

use axum::{
    extract::{DefaultBodyLimit, FromRequestParts, Path, State},
    http::{header::AUTHORIZATION, request::Parts, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rustcraft_protocol::{
    api::{
        ErrorCode, GhostRun, GhostSaved, GhostUpload, HabitantsPolicy, HabitantsReport, HallView,
        LobbyRequest, NetworkGameInfo, NetworkPlace, NetworkProfile, NetworkStatus,
        PartyCommandRequest, PartyCommandResponse, PartyPresence, PartyPresenceResponse,
        PhaseRequest, QueueRequest, RealmKind, ReportRequest, ResultsRequest, ResultsResponse,
        WarningsDelivered, WorkshopRequest, WorkshopView,
    },
    REALM_AUTH_SCHEME,
};
use uuid::Uuid;

use super::{ghosts, hall, moderation, nights, parties, profiles, workshop};
use crate::{
    error::AppError,
    live::Topic,
    realms::{parse_kind, token_hash},
    routes::ApiJson,
    sessions::Session,
    AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/network", get(network))
        .route("/v1/network/profile", get(own_profile))
        .route("/v1/network/profiles/{account}", get(profile))
        .route("/v1/network/games", get(games))
        .route("/v1/network/queue", post(queue))
        .route("/v1/network/lobby", post(lobby))
        .route("/v1/network/phase", put(phase))
        .route("/v1/network/results", post(results))
        .route("/v1/network/reports", post(report))
        .route("/v1/network/warnings/delivered", post(warnings_delivered))
        .route("/v1/network/parties", put(party_presence))
        .route("/v1/network/habitants", put(habitants))
        .route("/v1/network/parties/command", post(party_command))
        .route("/v1/network/workshop", post(workshop))
        .route("/v1/network/hall", get(hall_of_records))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .merge(
            Router::new()
                .route(
                    "/v1/network/ghosts/{course}/{account}",
                    get(load_ghost).put(save_ghost),
                )
                // a ghost is up to 128 KiB, a third more in base64
                .layer(DefaultBodyLimit::max(256 * 1024)),
        )
}

/// The realm of the official network whose server calls, found by its realm token: a hosted
/// world's server gets 403, a token no running realm has 401.
pub struct Caller {
    pub id: Uuid,
    pub kind: RealmKind,
    pub game: Option<String>,
    /// The hash of the token, which names the current start of the realm.
    pub run: [u8; 32],
}

impl FromRequestParts<AppState> for Caller {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let unauthorized =
            || AppError::new(ErrorCode::Unauthorized, "This is not a realm's token.");
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix(REALM_AUTH_SCHEME))
            .and_then(|value| value.strip_prefix(' '))
            .and_then(|token| URL_SAFE_NO_PAD.decode(token.trim()).ok())
            .ok_or_else(unauthorized)?;
        let run = token_hash(&token);
        // a lookup by the hash of a random 256-bit token tells nothing of the tokens
        let found: Option<(Uuid, String, Option<String>)> = sqlx::query_as(
            "SELECT id, kind, game FROM realms \
             WHERE token_hash = $1 AND state IN ('starting', 'running')",
        )
        .bind(&run[..])
        .fetch_optional(&state.db)
        .await?;
        let (id, kind, game) = found.ok_or_else(unauthorized)?;
        let kind = parse_kind(&kind);
        if !kind.is_public() {
            return Err(AppError::new(
                ErrorCode::Forbidden,
                "Only the realms of the official network can do that.",
            ));
        }
        Ok(Self {
            id,
            kind,
            game,
            run,
        })
    }
}

impl Caller {
    /// The game of a game instance; 403 for a lobby.
    fn game(&self) -> Result<&str, AppError> {
        match (self.kind, &self.game) {
            (RealmKind::Game, Some(game)) => Ok(game),
            _ => Err(AppError::new(
                ErrorCode::Forbidden,
                "Only a game instance can do that.",
            )),
        }
    }
}

/// 200 with an address, 202 while the instance starts.
fn place(place: NetworkPlace) -> (StatusCode, Json<NetworkPlace>) {
    let status = match place {
        NetworkPlace::Address(_) => StatusCode::OK,
        NetworkPlace::Pending { .. } => StatusCode::ACCEPTED,
    };
    (status, Json(place))
}

/// Where the account joins the network, and the games being played: any active account may.
async fn network(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<NetworkStatus>, AppError> {
    let lobby = super::lobby_waited(&state, session.account_id).await?;
    let games = super::games_shown(&state).await?;
    Ok(Json(NetworkStatus { lobby, games }))
}

async fn own_profile(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<NetworkProfile>, AppError> {
    Ok(Json(
        profiles::profile(&state.db, &state.realms.games.get(), session.account_id).await?,
    ))
}

async fn profile(
    State(state): State<AppState>,
    _caller: Caller,
    Path(account): Path<String>,
) -> Result<Json<NetworkProfile>, AppError> {
    let account = Uuid::parse_str(&account)
        .map_err(|_| AppError::new(ErrorCode::NotFound, "No account has that id."))?;
    Ok(Json(
        profiles::profile(&state.db, &state.realms.games.get(), account).await?,
    ))
}

async fn games(
    State(state): State<AppState>,
    _caller: Caller,
) -> Result<Json<Vec<NetworkGameInfo>>, AppError> {
    Ok(Json(super::catalogue(&state).await?))
}

async fn queue(
    State(state): State<AppState>,
    _caller: Caller,
    ApiJson(request): ApiJson<QueueRequest>,
) -> Result<(StatusCode, Json<NetworkPlace>), AppError> {
    Ok(place(
        super::queue(&state, request.account, &request.game).await?,
    ))
}

async fn lobby(
    State(state): State<AppState>,
    _caller: Caller,
    ApiJson(request): ApiJson<LobbyRequest>,
) -> Result<(StatusCode, Json<NetworkPlace>), AppError> {
    Ok(place(super::to_lobby(&state, request.account).await?))
}

async fn phase(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<PhaseRequest>,
) -> Result<StatusCode, AppError> {
    caller.game()?;
    profiles::set_phase(
        &state.db,
        caller.id,
        request.phase,
        request.players,
        request.max_players,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn results(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<ResultsRequest>,
) -> Result<Json<ResultsResponse>, AppError> {
    let game = caller.game()?;
    let credited = profiles::report(&state, caller.id, game, &caller.run, &request).await?;
    // the points of the Game Nights played there; the coins are credited whatever comes of them
    if let Err(err) = nights::results(&state, caller.id, game, &request.results).await {
        tracing::warn!(
            "Could not score the Game Nights of {}: {}",
            caller.id,
            err.message
        );
    }
    Ok(Json(credited))
}

/// A player of the calling server reports another: 201 once written.
async fn report(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<ReportRequest>,
) -> Result<StatusCode, AppError> {
    moderation::report(&state.db, caller.id, &request).await?;
    state.notify(Topic::Reports);
    state.notify(Topic::Pulse);
    Ok(StatusCode::CREATED)
}

/// A server of the network showed warnings of its config to their players: they are delivered.
async fn warnings_delivered(
    State(state): State<AppState>,
    _caller: Caller,
    ApiJson(request): ApiJson<WarningsDelivered>,
) -> Result<StatusCode, AppError> {
    if moderation::delivered(&state.db, &request.ids).await? > 0 {
        // the files say when the player saw it
        state.notify(Topic::Accounts);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// A server of the network tells who is connected to it, and learns what they must of their
/// groups.
async fn party_presence(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<PartyPresence>,
) -> Result<Json<PartyPresenceResponse>, AppError> {
    Ok(Json(
        parties::presence(&state, caller.id, &request.accounts).await?,
    ))
}

/// A server of the network tells which habitants it runs now, and learns how many it may run
/// and which not (`crate::habitants`).
async fn habitants(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<HabitantsReport>,
) -> Result<Json<HabitantsPolicy>, AppError> {
    let before = state.habitants.counts(std::time::Instant::now());
    state.habitants.report(
        caller.id,
        caller.game.as_deref(),
        &request.habitants,
        std::time::Instant::now(),
        time::OffsetDateTime::now_utc(),
    );
    let after = state.habitants.counts(std::time::Instant::now());
    if before != after {
        state.notify(Topic::Habitants);
    }
    Ok(Json(crate::habitants::policy(&state, caller.id).await?))
}

/// A player of a server of the network runs `/party`.
async fn party_command(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<PartyCommandRequest>,
) -> Result<Json<PartyCommandResponse>, AppError> {
    let in_lobby = caller.kind == RealmKind::Lobby;
    Ok(Json(
        parties::command(&state, request.account, in_lobby, &request.command).await?,
    ))
}

/// A player of a server of the network looks in the Workshop, buys, wears or takes off a
/// cosmetic.
async fn workshop(
    State(state): State<AppState>,
    _caller: Caller,
    ApiJson(request): ApiJson<WorkshopRequest>,
) -> Result<Json<WorkshopView>, AppError> {
    Ok(Json(
        workshop::workshop(&state.db, request.account, &request.action).await?,
    ))
}

/// The Hall of Records: the record of each game of the catalogue, and the crowned.
async fn hall_of_records(
    State(state): State<AppState>,
    _caller: Caller,
) -> Result<Json<HallView>, AppError> {
    let games = super::catalogue_ids(&state);
    let mut conn = state.db.acquire().await?;
    Ok(Json(hall::hall(&mut conn, &games).await?))
}

/// Keeps a run of a player on a course of the calling instance's game, when it is the player's
/// best.
async fn save_ghost(
    State(state): State<AppState>,
    caller: Caller,
    Path((course, account)): Path<(String, String)>,
    ApiJson(upload): ApiJson<GhostUpload>,
) -> Result<Json<GhostSaved>, AppError> {
    let game = caller.game()?;
    let account = Uuid::parse_str(&account)
        .map_err(|_| AppError::new(ErrorCode::NotFound, "No account has that id."))?;
    Ok(Json(
        ghosts::save(&state.db, game, &course, account, &upload).await?,
    ))
}

/// The best run of a player on a course of the calling instance's game, or the course's record
/// (`record` for the account).
async fn load_ghost(
    State(state): State<AppState>,
    caller: Caller,
    Path((course, account)): Path<(String, String)>,
) -> Result<Json<GhostRun>, AppError> {
    let game = caller.game()?;
    let account = match account.as_str() {
        "record" => None,
        account => Some(
            Uuid::parse_str(account)
                .map_err(|_| AppError::new(ErrorCode::NotFound, "No account has that id."))?,
        ),
    };
    Ok(Json(ghosts::load(&state.db, game, &course, account).await?))
}
