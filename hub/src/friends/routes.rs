//! `/v1/friends`: the friends of the account of the game's session.

use std::time::Instant;

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    routing::{delete, get, post, put},
    Json, Router,
};
use rustcraft_protocol::{
    api::ErrorCode,
    friends::{FriendRequestOutcome, FriendSettings, FriendsSync, FriendsView, SendFriendRequest},
};
use uuid::Uuid;

use super::join;
use crate::{error::AppError, routes::ApiJson, sessions::Session, AppState};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/friends", get(view))
        .route("/v1/friends/sync", post(sync))
        .route("/v1/friends/settings", put(settings))
        .route("/v1/friends/requests", post(send_request))
        .route("/v1/friends/requests/{account}", delete(drop_requests))
        .route("/v1/friends/requests/{account}/accept", post(accept))
        .route("/v1/friends/blocks/{account}", put(block).delete(unblock))
        .route("/v1/friends/invites/{account}", delete(decline))
        .route("/v1/friends/{account}", delete(remove))
        .route("/v1/friends/{account}/invite", post(invite))
        .route("/v1/friends/{account}/join", post(join_friend))
        .layer(DefaultBodyLimit::max(16 * 1024))
}

/// The account of a path: an id that names no one is 404, as an account that does not exist.
fn account_id(text: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(text).map_err(|_| AppError::new(ErrorCode::NotFound, "No player has that id."))
}

async fn view(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<FriendsView>, AppError> {
    Ok(Json(super::view(&state, session.account_id).await?))
}

/// Keeps where the game says its player is, and answers the view.
async fn sync(
    State(state): State<AppState>,
    session: Session,
    ApiJson(request): ApiJson<FriendsSync>,
) -> Result<Json<FriendsView>, AppError> {
    super::sync(&state, session.account_id, &request.activity).await?;
    Ok(Json(super::view(&state, session.account_id).await?))
}

async fn settings(
    State(state): State<AppState>,
    session: Session,
    ApiJson(request): ApiJson<FriendSettings>,
) -> Result<Json<FriendSettings>, AppError> {
    super::set_settings(&state, session.account_id, &request).await?;
    Ok(Json(request))
}

/// A request to the player of the name: 20 per 10 minutes per account, then 429.
async fn send_request(
    State(state): State<AppState>,
    session: Session,
    ApiJson(request): ApiJson<SendFriendRequest>,
) -> Result<Json<FriendRequestOutcome>, AppError> {
    state.friends.request(session.account_id, Instant::now())?;
    Ok(Json(
        super::send_request(&state, session.account_id, &request.name).await?,
    ))
}

async fn accept(
    State(state): State<AppState>,
    session: Session,
    Path(account): Path<String>,
) -> Result<StatusCode, AppError> {
    super::accept(&state, session.account_id, account_id(&account)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Declines the request of the account, or cancels the one sent to it.
async fn drop_requests(
    State(state): State<AppState>,
    session: Session,
    Path(account): Path<String>,
) -> Result<StatusCode, AppError> {
    super::drop_requests(&state, session.account_id, account_id(&account)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove(
    State(state): State<AppState>,
    session: Session,
    Path(account): Path<String>,
) -> Result<StatusCode, AppError> {
    super::remove(&state, session.account_id, account_id(&account)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn block(
    State(state): State<AppState>,
    session: Session,
    Path(account): Path<String>,
) -> Result<StatusCode, AppError> {
    super::block(&state, session.account_id, account_id(&account)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unblock(
    State(state): State<AppState>,
    session: Session,
    Path(account): Path<String>,
) -> Result<StatusCode, AppError> {
    super::unblock(&state, session.account_id, account_id(&account)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn invite(
    State(state): State<AppState>,
    session: Session,
    Path(account): Path<String>,
) -> Result<StatusCode, AppError> {
    join::invite(&state, session.account_id, account_id(&account)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn decline(
    State(state): State<AppState>,
    session: Session,
    Path(account): Path<String>,
) -> Result<StatusCode, AppError> {
    join::decline(&state, session.account_id, account_id(&account)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn join_friend(
    State(state): State<AppState>,
    session: Session,
    Path(account): Path<String>,
) -> Result<Json<rustcraft_protocol::friends::JoinTicket>, AppError> {
    Ok(Json(
        join::join(&state, session.account_id, account_id(&account)?).await?,
    ))
}
