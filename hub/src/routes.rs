//! The routes of the hub API.

use axum::{
    extract::{FromRequest, Request, State},
    routing::get,
    Json, Router,
};
use rustcraft_protocol::{
    api::{ErrorCode, HubKey, WellKnown, API_VERSION},
    identity::key_to_hex,
    PROTOCOL_ID,
};
use serde::de::DeserializeOwned;

use crate::{
    account_web, accounts, admin_web, certificates, cloud,
    error::AppError,
    friends,
    gateway::{self, GatewayState},
    hosting, network, packs, realms, status, telemetry, update, web, AppState, SIGNING_KEY_ID,
};

pub fn router(state: AppState) -> Router {
    let admin_ui = state.admin_ui.clone();
    let gateway = gateway::routes(GatewayState {
        gateway: state.gateway.clone(),
        sessions: Some(state.db.clone()),
        trusted_proxies: state.trusted_proxies.clone(),
    });
    // The routes of the game, which the pages of the browser game call from their own origin.
    // They take the session from `Authorization`, never from a cookie; those of servers among
    // them take a realm token.
    let game = Router::new()
        .route("/.well-known/rustcraft-hub", get(well_known))
        .route("/healthz", get(healthz))
        .merge(accounts::routes())
        .merge(certificates::routes())
        .merge(realms::routes())
        .merge(network::routes())
        .merge(update::routes())
        .merge(hosting::routes())
        .merge(friends::routes())
        .merge(telemetry::routes())
        .merge(cloud::routes())
        .route_layer(web::cors(state.web_origins.clone()));
    let router = Router::new()
        .merge(game)
        // its own origins, `--status-origins`
        .merge(status::routes())
        .merge(packs::routes())
        // the site's account pages, with their cookie (CORS with credentials)
        .merge(account_web::routes(&state))
        // its own pages only, with their cookie
        .merge(admin_web::routes(&state))
        .with_state(state)
        .merge(gateway);
    match admin_ui {
        Some(ui) => router.merge(admin_web::files::routes(ui)),
        None => router,
    }
}

async fn well_known(State(state): State<AppState>) -> Json<WellKnown> {
    Json(WellKnown {
        name: state.name.to_string(),
        url: state.public_url.to_string(),
        api_version: API_VERSION,
        keys: vec![HubKey {
            id: SIGNING_KEY_ID,
            public_key: key_to_hex(&state.signing_key.verifying_key().to_bytes()),
        }],
        protocol_id: PROTOCOL_ID,
    })
}

/// 200 when the database answers, 500 otherwise.
async fn healthz(State(state): State<AppState>) -> Result<&'static str, AppError> {
    sqlx::query("SELECT 1").execute(&state.db).await?;
    Ok("ok")
}

/// A JSON body whose rejection is an `invalid_request` error of the spec.
pub struct ApiJson<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for ApiJson<T> {
    type Rejection = AppError;

    async fn from_request(request: Request, state: &S) -> Result<Self, AppError> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) => Err(AppError::new(
                ErrorCode::InvalidRequest,
                rejection.body_text(),
            )),
        }
    }
}
