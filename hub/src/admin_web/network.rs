//! The Official server page of the web admin, beside the instances, reports and mutes of
//! `super`: the card of the lobby, waking it, when the network sleeps, the season and the whim of
//! the week, the games with their kill switch, and the versioned configuration of the network
//! (`network::versions`): its draft, diff, publication and history.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use rustcraft_protocol::{
    api::{ErrorCode, SeasonPhase},
    season::WEEKS,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::{actor, invalid, unix};
use crate::{
    error::AppError,
    feed,
    live::Topic,
    network::{
        self, rounds_week, seasons,
        settings::{self, SleepView},
        versions::{self, Draft, Hunk, Refusal, Version, VersionSummary},
        waits, whims, Catalogue, Problem, Rewards, Wake, WhimWeek, NO_WHIM,
    },
    routes::ApiJson,
    sessions::{AdminSession, StaffSession},
    AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/network/overview", get(overview))
        .route("/network/lobby/wake", post(wake))
        .route("/network/lobby/sleep", post(sleep_lobby))
        .route("/network/settings", put(set_sleep))
        .route("/network/games/{id}/enabled", put(set_enabled))
        .route("/network/whim", put(set_whim))
        .route("/network/config", get(config))
        .route(
            "/network/config/draft",
            put(save_draft).delete(discard_draft),
        )
        .route("/network/config/publish", post(publish))
        .route("/network/config/versions/{version}", get(version))
        .route("/network/config/versions/{version}/restore", post(restore))
}

impl IntoResponse for Refusal {
    /// 400 with the problems of each field, after the first one's message:
    /// `{"error": "invalid_request", "message": "…", "problems": [{"field", "message"}]}`.
    fn into_response(self) -> Response {
        match self {
            Refusal::Error(error) => error.into_response(),
            Refusal::Invalid(problems) => {
                let message = problems
                    .first()
                    .map_or("The configuration is not valid.", |p| p.message.as_str());
                let body = json!({
                    "error": "invalid_request",
                    "message": message,
                    "problems": problems,
                });
                (StatusCode::BAD_REQUEST, Json(body)).into_response()
            }
        }
    }
}

// The card of the lobby

#[derive(Debug, Serialize)]
struct Lobby {
    /// `asleep`, `starting`, `open`, `stopping` or `failed`.
    state: &'static str,
    /// When it came to that state; none when no lobby ever ran.
    since: Option<i64>,
    /// The players of the lobbies running.
    players: i64,
    /// The lobbies starting or running.
    lobbies: i64,
    /// Why the last one failed.
    failed_reason: Option<String>,
    /// How long the last one had been without a player when it was stopped for it, in seconds.
    idle_stopped_after: Option<i32>,
    /// The admin who woke the lobby open or starting (`admin:<name>`); none when a player's
    /// arrival started it.
    woken_by: Option<String>,
    /// The admin who put the lobby asleep to sleep at once; none when it slept by itself.
    slept_by: Option<String>,
}

type LobbyRow = (
    Uuid,
    String,
    OffsetDateTime,
    i32,
    Option<String>,
    Option<i32>,
);

/// The actor of the last `action` on the lobby `realm` in the `window` before `at`.
async fn lobby_actor(
    state: &AppState,
    action: &str,
    realm: Uuid,
    at: OffsetDateTime,
    window: Duration,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT actor FROM audit_log WHERE action = $1 \
             AND (details->>'realm_id' = $2 OR details->'realm_ids' ? $2) \
             AND at BETWEEN $3 AND $4 ORDER BY at DESC, id DESC LIMIT 1",
    )
    .bind(action)
    .bind(realm.to_string())
    .bind(at - window)
    .bind(at + Duration::seconds(5))
    .fetch_optional(&state.db)
    .await
}

async fn lobby(state: &AppState) -> Result<Lobby, sqlx::Error> {
    let rows: Vec<LobbyRow> = sqlx::query_as(
        "SELECT id, state, state_changed_at, players, failed_reason, idle_stopped_after \
         FROM realms \
         WHERE kind = 'lobby' AND state <> 'archived' ORDER BY state_changed_at DESC, id",
    )
    .fetch_all(&state.db)
    .await?;
    let up = |wanted: &'static str| rows.iter().filter(move |row| row.1 == wanted);
    let lobbies = up("running").count() + up("starting").count();
    let players = up("running").map(|row| i64::from(row.3)).sum();
    // the oldest of those open, else the newest of the others
    let (shown, row) = if let Some(row) = up("running").next_back() {
        ("open", Some(row))
    } else if let Some(row) = up("starting").next() {
        ("starting", Some(row))
    } else {
        match rows.first() {
            Some(row) if row.1 == "stopping" => ("stopping", Some(row)),
            Some(row) if row.1 == "failed" => ("failed", Some(row)),
            row => ("asleep", row),
        }
    };
    // a wake comes before the lobby starts, and its start before it runs
    let woken_by = match row {
        Some(row) if matches!(shown, "open" | "starting") => {
            lobby_actor(
                state,
                "network_lobby_woken",
                row.0,
                row.2,
                Duration::minutes(10),
            )
            .await?
        }
        _ => None,
    };
    let slept_by = match row {
        Some(row) if shown == "asleep" => {
            lobby_actor(
                state,
                "network_lobby_slept",
                row.0,
                row.2,
                Duration::minutes(2),
            )
            .await?
        }
        _ => None,
    };
    Ok(Lobby {
        state: shown,
        since: row.map(|row| unix(row.2)),
        players,
        lobbies: lobbies as i64,
        failed_reason: row
            .filter(|row| row.1 == "failed")
            .and_then(|row| row.4.clone()),
        idle_stopped_after: row.filter(|_| shown == "asleep").and_then(|row| row.5),
        woken_by,
        slept_by,
    })
}

// The season and the whim

#[derive(Debug, Serialize)]
struct GameRef {
    id: String,
    name: String,
}

fn game_ref(catalogue: &Catalogue, id: &str) -> GameRef {
    GameRef {
        id: id.to_owned(),
        name: catalogue
            .game(id)
            .map_or_else(|| id.to_owned(), |game| game.name.clone()),
    }
}

#[derive(Debug, Serialize)]
struct SeasonWeekItem {
    week: u32,
    monday: String,
    featured: Option<GameRef>,
    /// The week running.
    current: bool,
}

#[derive(Debug, Serialize)]
struct SeasonItem {
    number: u32,
    start: String,
    /// The day after its last.
    end: String,
    phase: SeasonPhase,
}

#[derive(Debug, Serialize)]
struct SeasonView {
    /// The season running, else the last one over, else the next one; none without seasons.
    number: Option<u32>,
    phase: Option<SeasonPhase>,
    /// The week running, from 1; 0 when none runs.
    week: u32,
    weeks: u32,
    /// The days before it begins or ends.
    days: u32,
    /// The weeks of the season running or to come, with their featured mode.
    schedule: Vec<SeasonWeekItem>,
    /// Every season of the configuration.
    seasons: Vec<SeasonItem>,
    /// The Monday the next season may begin on: the day after the last one, or the next Monday.
    next_start: String,
}

fn next_monday(day: Date) -> Date {
    let days = (7 - day.weekday().number_days_from_monday()) % 7;
    day + Duration::days(i64::from(if days == 0 { 7 } else { days }))
}

fn season_view(catalogue: &Catalogue, today: Date) -> SeasonView {
    let now = seasons::on(catalogue, today);
    let phase_of = |season: &network::Season| {
        if today < season.start {
            SeasonPhase::Upcoming
        } else if today < seasons::end(season) {
            SeasonPhase::Running
        } else {
            SeasonPhase::Over
        }
    };
    let shown = now
        .as_ref()
        .filter(|now| now.phase != SeasonPhase::Over)
        .and_then(|now| {
            catalogue
                .seasons
                .iter()
                .find(|season| season.number == now.number)
        });
    let schedule = shown
        .map(|season| {
            (1..=WEEKS)
                .map(|week| {
                    let monday = season.start + Duration::weeks(i64::from(week - 1));
                    SeasonWeekItem {
                        week,
                        monday: monday.to_string(),
                        featured: seasons::featured(catalogue, season.number, week)
                            .map(|id| game_ref(catalogue, &id)),
                        current: monday <= today && today < monday + Duration::weeks(1),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let next_start = catalogue
        .seasons
        .last()
        .map(seasons::end)
        .filter(|end| *end > today)
        .unwrap_or_else(|| next_monday(today));
    SeasonView {
        number: now.as_ref().map(|now| now.number),
        phase: now.as_ref().map(|now| now.phase),
        week: now.as_ref().map_or(0, |now| now.week),
        weeks: WEEKS,
        days: now.as_ref().map_or(0, |now| now.days),
        schedule,
        seasons: catalogue
            .seasons
            .iter()
            .map(|season| SeasonItem {
                number: season.number,
                start: season.start.to_string(),
                end: seasons::end(season).to_string(),
                phase: phase_of(season),
            })
            .collect(),
        next_start: next_start.to_string(),
    }
}

#[derive(Debug, Serialize)]
struct WhimItem {
    id: &'static str,
    name: &'static str,
    text: &'static str,
    /// The games of the configuration it plays in.
    games: Vec<String>,
}

fn whim_item(def: &'static whims::WhimDef, catalogue: &Catalogue) -> WhimItem {
    WhimItem {
        id: def.id,
        name: def.name,
        text: def.text,
        games: catalogue
            .games
            .iter()
            .filter(|game| def.games.contains(&game.id.as_str()))
            .map(|game| game.id.clone())
            .collect(),
    }
}

#[derive(Debug, Serialize)]
struct WhimView {
    /// The Monday of this week of UTC.
    week: String,
    /// The whim playing this week; none when an admin forced none.
    current: Option<WhimItem>,
    /// The whim whose turn this week is.
    turn: WhimItem,
    /// Whether an admin forced this week's whim (or none).
    forced: bool,
    /// The whims an admin may force.
    options: Vec<WhimItem>,
}

fn whim_view(catalogue: &Catalogue, monday: Date) -> WhimView {
    WhimView {
        week: monday.to_string(),
        current: whims::def_of_week(monday, catalogue).map(|def| whim_item(def, catalogue)),
        turn: whim_item(whims::turn_of_week(monday), catalogue),
        forced: whims::forced(monday, catalogue).is_some(),
        options: whims::WHIMS
            .iter()
            .map(|def| whim_item(def, catalogue))
            .collect(),
    }
}

// The overview

#[derive(Debug, Serialize)]
struct GameItem {
    id: String,
    name: String,
    enabled: bool,
    min_players: u32,
    max_players: u32,
    rewards: Rewards,
    /// The rounds reported in the last 7 days.
    rounds_week: u32,
    players: u32,
    instances: u32,
    /// The average wait of its players for their round over 7 days, in seconds, and how many
    /// waits it averages (`network::waits`); none without one.
    avg_wait_secs: Option<f64>,
    waits_week: i64,
}

#[derive(Debug, Serialize)]
struct ConfigSummary {
    version: i32,
    author: String,
    note: String,
    published_at: i64,
    /// Whether a draft waits.
    draft: bool,
}

#[derive(Debug, Serialize)]
struct Overview {
    lobby: Lobby,
    /// The players of the lobbies and the games.
    players: i64,
    /// The most players online on the network today (UTC).
    peak_today: u32,
    /// Who waits for a round now, and the longest wait of the day.
    queue: waits::QueueNow,
    /// The realms of the network that hold a slot, and how many may.
    slots_used: i64,
    slots: u16,
    sleep: SleepView,
    season: SeasonView,
    whim: WhimView,
    games: Vec<GameItem>,
    config: ConfigSummary,
}

/// `GET /v1/admin/network/overview`: what the Official server page shows above its instances.
async fn overview(
    State(state): State<AppState>,
    _session: StaffSession,
) -> Result<Json<Overview>, AppError> {
    let version = versions::current(&state).await?;
    let catalogue = state.realms.games.get();
    let (players, slots_used): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(sum(players) FILTER (WHERE state IN ('starting', 'running')), 0)::bigint, \
             count(*) FILTER (WHERE slot IS NOT NULL) \
         FROM realms WHERE kind <> 'hosted'",
    )
    .fetch_one(&state.db)
    .await?;
    let live = network::games(&state.db).await?;
    let week = rounds_week(&state.db).await?;
    let waited = waits::average_week(&state.db).await?;
    let games = catalogue
        .games
        .iter()
        .map(|game| {
            let now = live.iter().find(|live| live.id == game.id);
            GameItem {
                id: game.id.clone(),
                name: game.name.clone(),
                enabled: game.enabled,
                min_players: game.min_players,
                max_players: game.max_players,
                rewards: game.rewards.clone(),
                rounds_week: week
                    .iter()
                    .find(|(id, _)| *id == game.id)
                    .map_or(0, |&(_, rounds)| rounds),
                players: now.map_or(0, |now| now.players),
                instances: now.map_or(0, |now| now.instances),
                avg_wait_secs: waited.get(&game.id).map(|&(avg, _)| avg),
                waits_week: waited.get(&game.id).map_or(0, |&(_, n)| n),
            }
        })
        .collect();
    let today = seasons::today(&mut *state.db.acquire().await?).await?;
    let monday = whims::this_monday(&state.db).await?;
    let draft = versions::draft(&state.db).await?.is_some();
    let peak_today = feed::peak_today(&state.db)
        .await?
        .max(u32::try_from(players).unwrap_or(0));
    Ok(Json(Overview {
        lobby: lobby(&state).await?,
        players,
        peak_today,
        queue: waits::now(&state.db, &catalogue).await?,
        slots_used,
        slots: state.realms.network_max_running,
        sleep: settings::view(&state.db).await?,
        season: season_view(&catalogue, today),
        whim: whim_view(&catalogue, monday),
        games,
        config: ConfigSummary {
            version: version.number,
            author: version.author,
            note: version.note,
            published_at: unix(version.created_at),
            draft,
        },
    }))
}

#[derive(Debug, Serialize)]
struct WakeResponse {
    /// Whether a lobby started; false when one was starting or running already.
    started: bool,
    realm_id: Option<Uuid>,
}

/// `POST /v1/admin/network/lobby/wake`: starts a lobby, with no player, unless one is up.
async fn wake(
    State(state): State<AppState>,
    session: AdminSession,
) -> Result<Json<WakeResponse>, AppError> {
    let woke = network::wake_lobby(&state, &actor(&session)).await?;
    state.notify(Topic::Network);
    state.notify(Topic::Pulse);
    Ok(Json(match woke {
        Wake::Started(id) => WakeResponse {
            started: true,
            realm_id: Some(id),
        },
        Wake::Awake => WakeResponse {
            started: false,
            realm_id: None,
        },
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SleepNowRequest {
    /// Put it to sleep even with players in it, who are disconnected.
    #[serde(default)]
    force: bool,
}

#[derive(Debug, Serialize)]
struct SleepNowResponse {
    /// The lobbies stopped.
    stopped: usize,
    /// The players they held.
    players: i64,
}

/// `POST /v1/admin/network/lobby/sleep` `{"force"}`: stops the lobbies starting or running at
/// once, as the monitor does after the time without a player. With players in them and without
/// `force`, 400 `invalid_request`, which says how many. Audited `network_lobby_slept`.
async fn sleep_lobby(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(request): ApiJson<SleepNowRequest>,
) -> Result<Json<SleepNowResponse>, AppError> {
    let force = request.force;
    let actor = actor(&session);
    let slept = network::sleep_lobby(&state, &actor, force).await?;
    state.notify(Topic::Network);
    state.notify(Topic::Pulse);
    Ok(Json(SleepNowResponse {
        stopped: slept.stopped.len(),
        players: slept.players,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SleepRequest {
    idle_seconds: i64,
    ending_grace_seconds: i64,
}

/// `PUT /v1/admin/network/settings`: when the lobbies and games of the network sleep.
async fn set_sleep(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(request): ApiJson<SleepRequest>,
) -> Result<Json<SleepView>, AppError> {
    settings::check(request.idle_seconds, request.ending_grace_seconds).map_err(invalid)?;
    let actor = actor(&session);
    let mut tx = state.db.begin().await?;
    settings::set(
        &mut tx,
        actor.name(),
        request.idle_seconds,
        request.ending_grace_seconds,
    )
    .await?;
    actor
        .record(
            &mut tx,
            "network_sleep_set",
            None,
            json!({
                "idle_seconds": request.idle_seconds,
                "ending_grace_seconds": request.ending_grace_seconds,
            }),
        )
        .await?;
    tx.commit().await?;
    state.notify(Topic::Network);
    Ok(Json(settings::view(&state.db).await?))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EnabledRequest {
    enabled: bool,
}

/// `PUT /v1/admin/network/games/{id}/enabled`: the kill switch of a game, published at once as
/// a new version (and made to the draft too).
async fn set_enabled(
    State(state): State<AppState>,
    session: AdminSession,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<EnabledRequest>,
) -> Result<Json<ConfigVersionView>, Refusal> {
    let catalogue = state.realms.games.get();
    let game = catalogue
        .game(&id)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "There is no such game."))?;
    let note = format!(
        "{} {}",
        if request.enabled {
            "Turned on"
        } else {
            "Turned off"
        },
        game.name
    );
    let enabled = request.enabled;
    let version = versions::change(
        &state,
        &actor(&session),
        &note,
        json!({"game": id, "enabled": enabled}),
        |catalogue| {
            let game = catalogue
                .games
                .iter_mut()
                .find(|game| game.id == id)
                .ok_or("There is no such game.")?;
            game.enabled = enabled;
            Ok(())
        },
    )
    .await?;
    Ok(Json(version_view(version)))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WhimRequest {
    /// A whim's id, `none`, or nothing for the whim of the week's turn.
    whim: Option<String>,
}

/// `PUT /v1/admin/network/whim`: forces the whim of this week (or none), or gives it back its
/// turn's, published at once as a new version. The servers of the network read it in their
/// config when they start.
async fn set_whim(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(request): ApiJson<WhimRequest>,
) -> Result<Json<ConfigVersionView>, Refusal> {
    let monday = whims::this_monday(&state.db).await?;
    let wanted = request.whim.map(|whim| whim.trim().to_owned());
    let note = match wanted.as_deref() {
        None => format!("The whim of the week of {monday} back to its turn"),
        Some(NO_WHIM) => format!("No whim the week of {monday}"),
        Some(id) => format!(
            "{} the week of {monday}",
            whims::def(id).map_or(id, |def| def.name)
        ),
    };
    let version = versions::change(
        &state,
        &actor(&session),
        &note,
        json!({"week": monday.to_string(), "whim": wanted}),
        |catalogue| {
            catalogue.whims.retain(|forced| forced.week != monday);
            if let Some(whim) = &wanted {
                catalogue.whims.push(WhimWeek {
                    week: monday,
                    whim: whim.clone(),
                });
                catalogue.whims.sort_by_key(|forced| forced.week);
            }
            Ok(())
        },
    )
    .await?;
    Ok(Json(version_view(version)))
}

// The configuration

#[derive(Debug, Serialize)]
struct ConfigVersionView {
    version: i32,
    author: String,
    note: String,
    created_at: i64,
    config: Catalogue,
    toml: String,
}

fn version_view(version: Version) -> ConfigVersionView {
    ConfigVersionView {
        version: version.number,
        author: version.author,
        note: version.note,
        created_at: unix(version.created_at),
        config: version.catalogue,
        toml: version.content,
    }
}

#[derive(Debug, Serialize)]
struct DraftView {
    base_version: i32,
    author: String,
    updated_at: i64,
    config: Catalogue,
    toml: String,
    /// What it changes from the version in use.
    diff: Vec<Hunk>,
    /// Whether a version was published since it was made.
    stale: bool,
}

fn draft_view(draft: Draft, current: &Version) -> DraftView {
    DraftView {
        base_version: draft.base_version,
        author: draft.author,
        updated_at: unix(draft.updated_at),
        diff: versions::diff(&current.content, &draft.content),
        stale: draft.base_version != current.number,
        config: draft.catalogue,
        toml: draft.content,
    }
}

#[derive(Debug, Serialize)]
struct ConfigPage {
    current: ConfigVersionView,
    draft: Option<DraftView>,
    history: Vec<VersionSummary>,
    /// The ids of the whims a week may be forced to, `none` aside.
    whims: Vec<&'static str>,
}

/// `GET /v1/admin/network/config`: the version in use, the draft with its diff, the history.
async fn config(
    State(state): State<AppState>,
    _session: StaffSession,
) -> Result<Json<ConfigPage>, AppError> {
    let current = versions::current(&state).await?;
    let draft = versions::draft(&state.db).await?;
    Ok(Json(ConfigPage {
        draft: draft.map(|draft| draft_view(draft, &current)),
        history: versions::history(&state.db).await?,
        current: version_view(current),
        whims: whims::WHIMS.iter().map(|whim| whim.id).collect(),
    }))
}

#[derive(Debug, Serialize)]
struct VersionPage {
    #[serde(flatten)]
    version: ConfigVersionView,
    /// What it changed from the version before it.
    diff: Vec<Hunk>,
}

fn version_number(text: &str) -> Result<i32, AppError> {
    text.parse()
        .ok()
        .filter(|number| *number >= 1)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "There is no such version."))
}

/// `GET /v1/admin/network/config/versions/{version}`, with what it changed.
async fn version(
    State(state): State<AppState>,
    _session: StaffSession,
    Path(number): Path<String>,
) -> Result<Json<VersionPage>, AppError> {
    let number = version_number(&number)?;
    let version = versions::version(&state.db, number)
        .await?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "There is no such version."))?;
    let before = match number {
        1 => None,
        _ => versions::version(&state.db, number - 1).await?,
    };
    let diff = versions::diff(
        before.as_ref().map_or("", |before| before.content.as_str()),
        &version.content,
    );
    Ok(Json(VersionPage {
        version: version_view(version),
        diff,
    }))
}

/// The draft as the admin sends it: the configuration, as JSON, or its TOML.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftRequest {
    config: Option<Value>,
    toml: Option<String>,
}

fn whole(message: String) -> Refusal {
    Refusal::Invalid(vec![Problem {
        field: String::new(),
        message,
    }])
}

/// `PUT /v1/admin/network/config/draft`: writes the draft, checked as the file is; 400 with the
/// problems of each field.
async fn save_draft(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(request): ApiJson<DraftRequest>,
) -> Result<Json<DraftView>, Refusal> {
    let catalogue: Catalogue = match (request.config, request.toml) {
        (Some(config), None) => serde_json::from_value(config)
            .map_err(|error| whole(format!("The configuration does not read: {error}")))?,
        (None, Some(text)) => toml::from_str(&text)
            .map_err(|error| whole(format!("The TOML does not read: {}", error.message())))?,
        _ => return Err(invalid("Send the configuration as `config` or as `toml`.").into()),
    };
    let draft = versions::save_draft(&state, &actor(&session), catalogue).await?;
    let current = versions::current(&state).await?;
    Ok(Json(draft_view(draft, &current)))
}

/// `DELETE /v1/admin/network/config/draft`
async fn discard_draft(
    State(state): State<AppState>,
    session: AdminSession,
) -> Result<StatusCode, AppError> {
    if !versions::discard_draft(&state, &actor(&session)).await? {
        return Err(AppError::new(ErrorCode::NotFound, "There is no draft."));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteRequest {
    #[serde(default)]
    note: String,
}

/// `POST /v1/admin/network/config/publish`: the draft becomes the version in use.
async fn publish(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(request): ApiJson<NoteRequest>,
) -> Result<Json<ConfigVersionView>, AppError> {
    let version = versions::publish(&state, &actor(&session), &request.note).await?;
    Ok(Json(version_view(version)))
}

/// `POST /v1/admin/network/config/versions/{version}/restore`: publishes a copy of an old
/// version.
async fn restore(
    State(state): State<AppState>,
    session: AdminSession,
    Path(number): Path<String>,
    ApiJson(request): ApiJson<NoteRequest>,
) -> Result<Json<ConfigVersionView>, AppError> {
    let number = version_number(&number)?;
    let version = versions::restore(&state, &actor(&session), number, &request.note).await?;
    Ok(Json(version_view(version)))
}

#[cfg(test)]
mod tests {
    use time::Month;

    use super::*;

    fn day(month: Month, day: u8) -> Date {
        Date::from_calendar_date(2026, month, day).unwrap()
    }

    #[test]
    fn the_season_shows_its_six_weeks_and_where_the_next_may_begin() {
        let catalogue = Catalogue::default();
        // season 1 begins on Monday 7 December 2026
        let view = season_view(&catalogue, day(Month::December, 16));
        assert_eq!((view.number, view.week), (Some(1), 2));
        assert_eq!(view.schedule.len(), 6);
        assert!(view.schedule[1].current);
        assert_eq!(
            view.schedule[0].featured.as_ref().unwrap().id,
            catalogue.games[0].id
        );
        assert_eq!(view.next_start, "2027-01-18");
        // before it, it is to come; without any, the next Monday
        let before = season_view(&catalogue, day(Month::December, 3));
        assert_eq!(before.phase, Some(SeasonPhase::Upcoming));
        assert!(before.schedule.iter().all(|week| !week.current));
        let none = season_view(
            &Catalogue {
                seasons: Vec::new(),
                ..catalogue
            },
            day(Month::December, 3),
        );
        assert!(none.schedule.is_empty());
        assert_eq!(none.next_start, "2026-12-07");
    }
}
