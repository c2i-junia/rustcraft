//! The browser game: the CORS of the game's routes.

mod common;

use std::sync::Arc;

use axum::{
    body::Body,
    http::{header, Request, Response},
    Router,
};
use common::TestHub;
use rustcraft_hub::{router, web::WebOrigins};
use tower::ServiceExt;

/// The page of the game, `--web-origins` by default.
const GAME_PAGE: &str = "https://rustcraft.dev";
const OTHER_SITE: &str = "https://evil.example";

fn header_of(response: &Response<Body>, name: header::HeaderName) -> Option<String> {
    response
        .headers()
        .get(name)
        .map(|value| value.to_str().unwrap().to_owned())
}

/// The preflight of a page of `origin` before a `method` with the game's headers.
async fn preflight(app: &Router, path: &str, origin: &str, method: &str) -> Response<Body> {
    let request = Request::builder()
        .method("OPTIONS")
        .uri(path)
        .header(header::ORIGIN, origin)
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, method)
        .header(
            header::ACCESS_CONTROL_REQUEST_HEADERS,
            "authorization,content-type,x-rustcraft-game",
        )
        .body(Body::empty())
        .unwrap();
    app.clone().oneshot(request).await.unwrap()
}

async fn get_from(app: &Router, path: &str, origin: &str) -> Response<Body> {
    let request = Request::get(path)
        .header(header::ORIGIN, origin)
        .body(Body::empty())
        .unwrap();
    app.clone().oneshot(request).await.unwrap()
}

/// The bug: the web game cannot call the hub from its page, or another site can.
#[tokio::test]
async fn the_game_s_page_may_call_the_game_s_routes_and_another_site_may_not() {
    let hub = TestHub::start().await;
    // a route of the account, of the friends, of the telemetry
    for (path, method) in [
        ("/v1/me", "GET"),
        ("/v1/friends/requests", "POST"),
        ("/v1/telemetry/batches", "POST"),
        (
            "/v1/realms/00000000-0000-0000-0000-000000000001/start",
            "POST",
        ),
    ] {
        let allowed = preflight(&hub.app, path, GAME_PAGE, method).await;
        assert!(allowed.status().is_success(), "{path}");
        assert_eq!(
            header_of(&allowed, header::ACCESS_CONTROL_ALLOW_ORIGIN).as_deref(),
            Some(GAME_PAGE),
            "{path}"
        );
        let methods = header_of(&allowed, header::ACCESS_CONTROL_ALLOW_METHODS).unwrap();
        assert!(methods.contains(method), "{path}: {methods}");
        let headers = header_of(&allowed, header::ACCESS_CONTROL_ALLOW_HEADERS)
            .unwrap()
            .to_ascii_lowercase();
        for needed in ["authorization", "content-type", "x-rustcraft-game"] {
            assert!(headers.contains(needed), "{path}: {headers}");
        }
        assert!(header_of(&allowed, header::ACCESS_CONTROL_MAX_AGE).is_some());
        assert_eq!(
            header_of(&allowed, header::ACCESS_CONTROL_ALLOW_CREDENTIALS),
            None,
            "never with cookies"
        );

        let refused = preflight(&hub.app, path, OTHER_SITE, method).await;
        assert_eq!(
            header_of(&refused, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None,
            "{path}"
        );
    }

    // an error is readable by the page, and the wait it asks for
    let answer = get_from(&hub.app, "/v1/me", GAME_PAGE).await;
    assert_eq!(answer.status(), 401);
    assert_eq!(
        header_of(&answer, header::ACCESS_CONTROL_ALLOW_ORIGIN).as_deref(),
        Some(GAME_PAGE)
    );
    assert!(header_of(&answer, header::ACCESS_CONTROL_EXPOSE_HEADERS)
        .unwrap()
        .to_ascii_lowercase()
        .contains("retry-after"));
    let answer = get_from(&hub.app, "/v1/me", OTHER_SITE).await;
    assert_eq!(
        header_of(&answer, header::ACCESS_CONTROL_ALLOW_ORIGIN),
        None
    );
}

/// The bug: the web admin's cookie routes readable from the game's page, or any other.
#[tokio::test]
async fn the_web_admin_s_routes_get_no_cors() {
    let hub = TestHub::start().await;
    for path in ["/v1/admin/me", "/v1/admin/session", "/v1/admin/accounts"] {
        let preflight = preflight(&hub.app, path, GAME_PAGE, "POST").await;
        assert_eq!(
            header_of(&preflight, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None,
            "{path}"
        );
        let answer = get_from(&hub.app, path, GAME_PAGE).await;
        assert_eq!(
            header_of(&answer, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None,
            "{path}"
        );
    }
}

/// The bug: a local page let in by default, or never.
#[tokio::test]
async fn a_local_page_is_allowed_only_when_configured() {
    let hub = TestHub::start().await;
    let local = "http://127.0.0.1:5173";
    let answer = preflight(&hub.app, "/v1/me", local, "GET").await;
    assert_eq!(
        header_of(&answer, header::ACCESS_CONTROL_ALLOW_ORIGIN),
        None
    );

    let mut state = hub.state.clone();
    state.web_origins = Arc::new(WebOrigins::parse([GAME_PAGE, "http://127.0.0.1:*"]).unwrap());
    let app = router(state);
    let answer = preflight(&app, "/v1/me", local, "GET").await;
    assert_eq!(
        header_of(&answer, header::ACCESS_CONTROL_ALLOW_ORIGIN).as_deref(),
        Some(local)
    );
}
