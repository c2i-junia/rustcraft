//! The Habitants page of the web admin (`docs/reference/architecture/habitants.md`): `GET
//! /v1/admin/habitants`, the settings and the habitants each server of the network runs now, as
//! they reported them (`crate::habitants`); `PUT /v1/admin/habitants/settings`, an admin's, the
//! switch and the population factor, audited `habitants_set`. A moderator reads the page.

use std::collections::HashMap;

use axum::{extract::State, routing::get, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::{actor, invalid, unix};
use crate::{
    error::AppError,
    live::Topic,
    network::settings::{self, HabitantsSettings, POPULATION_FACTOR},
    routes::ApiJson,
    sessions::{AdminSession, StaffSession},
    AppState,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/habitants", get(habitants))
        .route("/habitants/settings", axum::routing::put(set_settings))
}

/// A habitant running now.
#[derive(Debug, Serialize)]
struct RunningItem {
    persona: u32,
    name: String,
    /// Its archetype's id (`tryhard`, `chill`…).
    archetype: &'static str,
    level: u32,
    /// The realm that runs it, `lobby` or `game`, and its game.
    realm: Uuid,
    kind: String,
    game: Option<String>,
    /// Since when that realm runs it, in Unix seconds.
    since: i64,
    /// The friend requests it got, which wait forever.
    friend_requests: i64,
}

#[derive(Debug, Serialize)]
struct HabitantsView {
    enabled: bool,
    population_factor: f64,
    population_factor_bounds: (f64, f64),
    /// How many personas there are.
    population: usize,
    /// The personas no server runs, since an account has their name.
    held_by_accounts: Vec<String>,
    /// The friend requests to habitants, in all.
    friend_requests: i64,
    running: Vec<RunningItem>,
}

async fn view(state: &AppState) -> Result<HabitantsView, AppError> {
    let settings = settings::habitants(&state.db).await?;
    let now = std::time::Instant::now();
    let running = state.habitants.running(now);
    let realms: Vec<Uuid> = running.keys().copied().collect();
    let kinds: HashMap<Uuid, (String, Option<String>)> =
        sqlx::query_as::<_, (Uuid, String, Option<String>)>(
            "SELECT id, kind, game FROM realms WHERE id = ANY($1)",
        )
        .bind(&realms)
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .map(|(id, kind, game)| (id, (kind, game)))
        .collect();
    let requests: HashMap<i32, i64> = sqlx::query_as::<_, (i32, i64)>(
        "SELECT persona, count(*) FROM habitant_friend_requests r \
         JOIN accounts a ON a.id = r.from_id WHERE a.status = 'active' GROUP BY persona",
    )
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .collect();
    let unix_now = time::OffsetDateTime::now_utc().unix_timestamp();
    let mut items: Vec<RunningItem> = running
        .into_iter()
        .flat_map(|(realm, habitants)| {
            let (kind, game) = kinds
                .get(&realm)
                .cloned()
                .unwrap_or_else(|| ("gone".to_owned(), None));
            habitants.into_iter().filter_map(move |running| {
                let persona = rustcraft_habitants::by_id(running.persona)?;
                Some(RunningItem {
                    persona: persona.id,
                    name: persona.name.clone(),
                    archetype: persona.archetype.id(),
                    level: persona.level_at(u64::try_from(unix_now).unwrap_or(0)),
                    realm,
                    kind: kind.clone(),
                    game: game.clone(),
                    since: unix(running.since),
                    friend_requests: 0,
                })
            })
        })
        .collect();
    for item in &mut items {
        let key = i32::try_from(item.persona).unwrap_or(i32::MAX);
        item.friend_requests = requests.get(&key).copied().unwrap_or(0);
    }
    items.sort_by(|a, b| {
        (a.kind.as_str(), &a.game, a.since, &a.name).cmp(&(
            b.kind.as_str(),
            &b.game,
            b.since,
            &b.name,
        ))
    });
    let held = crate::habitants::held_by_accounts(&state.db).await?;
    Ok(HabitantsView {
        enabled: settings.enabled,
        population_factor: settings.population_factor,
        population_factor_bounds: POPULATION_FACTOR,
        population: rustcraft_habitants::population().len(),
        held_by_accounts: held
            .into_iter()
            .filter_map(rustcraft_habitants::by_id)
            .map(|persona| persona.name.clone())
            .collect(),
        friend_requests: requests.values().sum(),
        running: items,
    })
}

/// `GET /v1/admin/habitants`.
async fn habitants(
    State(state): State<AppState>,
    _session: StaffSession,
) -> Result<Json<HabitantsView>, AppError> {
    Ok(Json(view(&state).await?))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsRequest {
    enabled: bool,
    population_factor: f64,
}

/// `PUT /v1/admin/habitants/settings`: the switch and the population factor (0 to 3). The
/// servers read them at their next report, within 30 seconds.
async fn set_settings(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(request): ApiJson<SettingsRequest>,
) -> Result<Json<HabitantsView>, AppError> {
    settings::check_habitants(request.population_factor).map_err(invalid)?;
    let actor = actor(&session);
    let mut tx = state.db.begin().await?;
    settings::set_habitants(
        &mut tx,
        actor.name(),
        HabitantsSettings {
            enabled: request.enabled,
            population_factor: request.population_factor,
        },
    )
    .await?;
    actor
        .record(
            &mut tx,
            "habitants_set",
            None,
            json!({
                "enabled": request.enabled,
                "population_factor": request.population_factor,
            }),
        )
        .await?;
    tx.commit().await?;
    state.notify(Topic::Habitants);
    Ok(Json(view(&state).await?))
}
