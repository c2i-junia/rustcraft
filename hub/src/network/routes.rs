//! The routes of the official network for the game client, on its session.

use axum::{extract::State, routing::get, Json, Router};
use rustcraft_protocol::api::NetworkStatus;

use crate::{error::AppError, sessions::Session, AppState};

pub fn routes() -> Router<AppState> {
    Router::new().route("/v1/network", get(network))
}

/// Where the account joins the network, and the games being played: any active account may.
async fn network(
    State(state): State<AppState>,
    _session: Session,
) -> Result<Json<NetworkStatus>, AppError> {
    let lobby = super::lobby(&state).await?;
    let games = super::games(&state.db).await?;
    Ok(Json(NetworkStatus { lobby, games }))
}
