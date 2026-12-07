//! `/v1/hosting`: a session of the relay for the account, and the codes to join one.

use std::time::Instant;

use axum::{extract::State, http::StatusCode, routing::post, Json, Router};
use rand::rngs::OsRng;
use rustcraft_protocol::{
    api::{ErrorCode, HostingGuest, HostingSession, JoinHostingRequest},
    relay::{format_code, parse_code},
};

use super::relay::{JoinError, Refusal, TooManySessions};
use crate::{error::AppError, ratelimit::ClientIp, routes::ApiJson, sessions::Session, AppState};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/hosting", post(open).delete(close))
        .route("/v1/hosting/join", post(join))
}

/// The relay's public address, or the refusal of a hub that runs none.
fn relay_address(state: &AppState) -> Result<String, AppError> {
    state.relay.public().map(str::to_owned).ok_or_else(|| {
        AppError::new(
            ErrorCode::RelayUnavailable,
            "This hub cannot open worlds to friends.",
        )
    })
}

/// Opens a session for the account, replacing the one it had.
async fn open(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<HostingSession>, AppError> {
    let relay = relay_address(&state)?;
    let mut out = Vec::new();
    let (paused, opened) = state.relay.with_sessions(|sessions| {
        let paused = sessions.limits().paused;
        let opened = sessions.open(session.account_id, &mut OsRng, Instant::now(), &mut out);
        (paused, opened)
    });
    state.relay.send_now(&out);
    let (code, host_token) = opened.map_err(|TooManySessions| {
        if paused {
            AppError::new(
                ErrorCode::RelayUnavailable,
                "Inviting friends is paused on this hub for now. Try again later.",
            )
        } else {
            AppError::new(
                ErrorCode::Full,
                "Too many players are inviting friends right now. Try again later.",
            )
        }
    })?;
    Ok(Json(HostingSession {
        code: format_code(&code),
        host_token,
        relay,
    }))
}

/// A guest token for the session of the code.
async fn join(
    State(state): State<AppState>,
    session: Session,
    ClientIp(ip): ClientIp,
    ApiJson(request): ApiJson<JoinHostingRequest>,
) -> Result<Json<HostingGuest>, AppError> {
    let relay = relay_address(&state)?;
    let now = Instant::now();
    let attempt = state.relay.joins.attempt(ip, now).inspect_err(|_| {
        state
            .relay
            .with_sessions(|sessions| sessions.refuse(Refusal::RateLimited))
    })?;
    let unknown = || {
        AppError::new(
            ErrorCode::NotFound,
            "No world is open with this code. Check it with your friend.",
        )
    };
    let Some(code) = parse_code(&request.code) else {
        state
            .relay
            .with_sessions(|sessions| sessions.refuse(Refusal::UnknownCode));
        return Err(unknown());
    };
    let joined = state
        .relay
        .with_sessions(|sessions| sessions.join(&code, session.account_id, &mut OsRng, now));
    match joined {
        Err(JoinError::UnknownCode | JoinError::NotHosting) => Err(unknown()),
        // The code was right: only wrong codes count.
        Err(JoinError::SessionFull) => {
            state.relay.joins.forgive(attempt);
            Err(AppError::new(
                ErrorCode::Full,
                "This world has as many friends as it takes.",
            ))
        }
        Ok(guest_token) => {
            state.relay.joins.forgive(attempt);
            Ok(Json(HostingGuest { guest_token, relay }))
        }
    }
}

/// Closes the account's session: its tokens die. 204 even when it had none.
async fn close(State(state): State<AppState>, session: Session) -> StatusCode {
    let mut out = Vec::new();
    state
        .relay
        .with_sessions(|sessions| sessions.close(session.account_id, Instant::now(), &mut out));
    state.relay.send_now(&out);
    StatusCode::NO_CONTENT
}
