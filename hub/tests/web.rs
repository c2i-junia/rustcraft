//! The browser game: the CORS of the game's routes, and the gateway to the game servers, through
//! a real WebSocket and real UDP sockets on 127.0.0.1.

mod common;

use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    body::Body,
    http::{header, Request, Response},
    Router,
};
use common::TestHub;
use futures::{SinkExt, StreamExt};
use http_body_util::BodyExt;
use rustcraft_hub::{
    gateway::{self, close, parse_allowed, Gateway, GatewayState, Limits, Targets},
    router,
    web::WebOrigins,
};
use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{self, client::IntoClientRequest, Message},
    MaybeTlsStream, WebSocketStream,
};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";
/// The page of the game, `--web-origins` by default.
const GAME_PAGE: &str = "https://rustcraft.dev";
const OTHER_SITE: &str = "https://evil.example";
/// How long a test waits for what must come, at most: a hang is a failure, not a wait.
const AT_MOST: Duration = Duration::from_secs(10);

type Browser = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// The game session of a new account.
async fn new_session(hub: &TestHub, username: &str) -> String {
    let response = hub
        .send(
            "POST",
            "/v1/accounts",
            PEER,
            None,
            Some(json!({"username": username, "password": PASSWORD})),
        )
        .await;
    assert_eq!(response.status(), 201);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    body["session"].as_str().unwrap().to_owned()
}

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

/// Serves `app` on 127.0.0.1 as the hub does, and gives its address.
async fn serve(app: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    address
}

/// The hub of `hub`, served, with a gateway of its own.
async fn hub_with_gateway(hub: &TestHub, targets: Targets, limits: Limits) -> SocketAddr {
    let mut state = hub.state.clone();
    state.gateway = Arc::new(Gateway::new(state.web_origins.clone(), targets, limits));
    serve(router(state)).await
}

/// A game server on 127.0.0.1, which the gateway may reach.
async fn game_server() -> (UdpSocket, Targets) {
    let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let allowed = parse_allowed(&server.local_addr().unwrap().to_string()).unwrap();
    (server, Targets::default().with_allowed([allowed]))
}

/// Opens the gateway to `to` from a page of `origin`, through `headers` too.
async fn open_with(
    hub: SocketAddr,
    to: &str,
    origin: Option<&str>,
    headers: &[(&'static str, &str)],
) -> Result<Browser, tungstenite::Error> {
    let mut request = format!("ws://{hub}/v1/gateway?to={to}")
        .into_client_request()
        .unwrap();
    if let Some(origin) = origin {
        request
            .headers_mut()
            .insert("origin", origin.parse().unwrap());
    }
    for (name, value) in headers {
        request.headers_mut().insert(*name, value.parse().unwrap());
    }
    tokio::time::timeout(AT_MOST, connect_async(request))
        .await
        .expect("the hub answers the upgrade")
        .map(|(browser, _)| browser)
}

async fn open(hub: SocketAddr, to: &str) -> Browser {
    open_with(hub, to, Some(GAME_PAGE), &[]).await.unwrap()
}

/// The next message of the gateway.
async fn next(browser: &mut Browser) -> Message {
    tokio::time::timeout(AT_MOST, browser.next())
        .await
        .expect("a message of the gateway")
        .expect("the connection is open")
        .unwrap()
}

/// Gives the session, which the gateway takes.
async fn log_in(browser: &mut Browser, session: &str) {
    let hello = json!({ "session": session }).to_string();
    browser.send(Message::text(hello)).await.unwrap();
    assert_eq!(next(browser).await, Message::text(r#"{"ok":true}"#));
}

/// The code the gateway closes with, past the datagrams before it.
async fn closed_with(browser: &mut Browser) -> u16 {
    loop {
        match next(browser).await {
            Message::Close(Some(frame)) => return frame.code.into(),
            Message::Close(None) => panic!("closed without a code"),
            _ => continue,
        }
    }
}

/// A datagram the server receives, and where from.
async fn receive(server: &UdpSocket) -> (Vec<u8>, SocketAddr) {
    let mut buffer = [0; 2048];
    let (len, from) = tokio::time::timeout(AT_MOST, server.recv_from(&mut buffer))
        .await
        .expect("a datagram for the server")
        .unwrap();
    (buffer[..len].to_vec(), from)
}

/// The bug: a datagram lost or changed on its way, another's datagram let in, or two browsers
/// sharing an address the server tells its clients apart by.
#[tokio::test]
async fn datagrams_cross_both_ways_and_only_the_server_s_come_back() {
    let hub = TestHub::start().await;
    let session = new_session(&hub, "alex").await;
    let (server, targets) = game_server().await;
    let to = server.local_addr().unwrap().to_string();
    let gateway = hub_with_gateway(&hub, targets, Limits::default()).await;

    let mut browser = open(gateway, &to).await;
    log_in(&mut browser, &session).await;
    browser
        .send(Message::binary(b"connect".to_vec()))
        .await
        .unwrap();
    let (datagram, from) = receive(&server).await;
    assert_eq!(datagram, b"connect");

    // a datagram of anyone else to the browser's socket is dropped
    let stranger = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    stranger.send_to(b"stranger", from).await.unwrap();
    server.send_to(b"challenge", from).await.unwrap();
    assert_eq!(
        next(&mut browser).await,
        Message::binary(b"challenge".to_vec())
    );
    // a burst, in order
    for n in 0..40u8 {
        server.send_to(&[n; 1200], from).await.unwrap();
    }
    for n in 0..40u8 {
        assert_eq!(next(&mut browser).await, Message::binary(vec![n; 1200]));
    }

    // another browser has an address of its own
    let mut other = open(gateway, &to).await;
    log_in(&mut other, &session).await;
    other
        .send(Message::binary(b"connect".to_vec()))
        .await
        .unwrap();
    let (_, other_from) = receive(&server).await;
    assert_ne!(other_from, from);
}

/// The bug: the realm host not reached where the probes reach it.
#[tokio::test]
async fn a_world_is_reached_at_the_probe_host() {
    // the worlds' slots start at this server's port
    let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = server.local_addr().unwrap().port();
    let hub = TestHub::start_with(move |hosting| hosting.base_port = port).await;
    let session = new_session(&hub, "alex").await;
    let gateway = serve(hub.app.clone()).await;

    let mut browser = open(gateway, &format!("{}:{port}", common::REALM_HOST)).await;
    log_in(&mut browser, &session).await;
    browser
        .send(Message::binary(b"status".to_vec()))
        .await
        .unwrap();
    assert_eq!(receive(&server).await.0, b"status");
}

/// The bug: an open proxy.
#[tokio::test]
async fn a_server_the_hub_does_not_hand_out_is_refused() {
    let hub = TestHub::start().await;
    let (server, _) = game_server().await;
    let gateway = serve(hub.app.clone()).await;
    let base = hub.state.realms.base_port;
    let past = base + 2 * hub.state.realms.slots;
    for to in [
        server.local_addr().unwrap().to_string(),
        format!("{}:{}", common::REALM_HOST, base - 1),
        format!("{}:{past}", common::REALM_HOST),
        format!("other.example:{base}"),
        "nothing".to_owned(),
    ] {
        let mut browser = open(gateway, &to).await;
        assert_eq!(closed_with(&mut browser).await, close::NOT_ALLOWED, "{to}");
    }
    let mut request = format!("ws://{gateway}/v1/gateway")
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("origin", GAME_PAGE.parse().unwrap());
    let (mut browser, _) = connect_async(request).await.unwrap();
    assert_eq!(closed_with(&mut browser).await, close::NOT_ALLOWED, "no to");
}

/// The bug: a page of any site using a player's session through the gateway.
#[tokio::test]
async fn a_page_of_another_origin_cannot_open_the_gateway() {
    let hub = TestHub::start().await;
    let gateway = serve(hub.app.clone()).await;
    let to = format!("{}:{}", common::REALM_HOST, hub.state.realms.base_port);
    for origin in [Some(OTHER_SITE), None] {
        match open_with(gateway, &to, origin, &[]).await {
            Err(tungstenite::Error::Http(response)) => {
                assert_eq!(response.status(), 403, "{origin:?}")
            }
            other => panic!("{origin:?}: {other:?}"),
        }
    }
}

/// The bug: the gateway carrying the datagrams of someone not logged in, or suspended.
#[tokio::test]
async fn the_first_message_must_be_the_session_of_an_active_account() {
    let hub = TestHub::start().await;
    let session = new_session(&hub, "alex").await;
    let sam = new_session(&hub, "sam").await;
    sqlx::query("UPDATE accounts SET status = 'suspended' WHERE username = 'sam'")
        .execute(&hub.state.db)
        .await
        .unwrap();
    let (server, targets) = game_server().await;
    let to = server.local_addr().unwrap().to_string();
    let limits = Limits {
        auth_timeout: Duration::from_millis(200),
        ..Limits::default()
    };
    let gateway = hub_with_gateway(&hub, targets, limits).await;

    for first in [
        Message::binary(b"connect".to_vec()),
        Message::text("hello"),
        Message::text(json!({"token": session}).to_string()),
        Message::text(json!({"session": "not-a-session"}).to_string()),
        Message::text(json!({"session": sam}).to_string()),
    ] {
        let mut browser = open(gateway, &to).await;
        browser.send(first.clone()).await.unwrap();
        assert_eq!(
            closed_with(&mut browser).await,
            close::UNAUTHORIZED,
            "{first:?}"
        );
    }
    // nothing in time
    let mut browser = open(gateway, &to).await;
    assert_eq!(closed_with(&mut browser).await, close::UNAUTHORIZED);
}

/// The bug: a message the gateway cannot carry as one datagram, cut or sent anyway.
#[tokio::test]
async fn only_datagrams_cross_once_the_session_is_given() {
    let hub = TestHub::start().await;
    let session = new_session(&hub, "alex").await;
    let (server, targets) = game_server().await;
    let to = server.local_addr().unwrap().to_string();
    let limits = Limits::default();
    let gateway = hub_with_gateway(&hub, targets, limits).await;

    // the largest datagram crosses
    let mut browser = open(gateway, &to).await;
    log_in(&mut browser, &session).await;
    let largest = vec![7u8; limits.max_datagram];
    browser
        .send(Message::binary(largest.clone()))
        .await
        .unwrap();
    assert_eq!(receive(&server).await.0, largest);
    // one more byte closes, and so does far more than the WebSocket reads
    for size in [limits.max_datagram + 1, 96 * 1024] {
        let mut browser = open(gateway, &to).await;
        log_in(&mut browser, &session).await;
        // the gateway may close before it all went
        let _ = browser.send(Message::binary(vec![7u8; size])).await;
        assert_eq!(closed_with(&mut browser).await, 1009, "{size} bytes");
    }
    let mut browser = open(gateway, &to).await;
    log_in(&mut browser, &session).await;
    browser.send(Message::text("connect")).await.unwrap();
    assert_eq!(closed_with(&mut browser).await, 1003);
}

/// The bug: a connection nobody uses held for good.
#[tokio::test]
async fn a_connection_without_a_datagram_either_way_closes() {
    let hub = TestHub::start().await;
    let session = new_session(&hub, "alex").await;
    let (server, targets) = game_server().await;
    let to = server.local_addr().unwrap().to_string();
    let limits = Limits {
        idle: Duration::from_millis(300),
        ..Limits::default()
    };
    let gateway = hub_with_gateway(&hub, targets, limits).await;
    let mut browser = open(gateway, &to).await;
    log_in(&mut browser, &session).await;
    assert_eq!(closed_with(&mut browser).await, close::IDLE);
}

/// The bug: one address, or one connection, taking the gateway.
#[tokio::test]
async fn over_its_limits_a_connection_is_closed() {
    let hub = TestHub::start().await;
    let session = new_session(&hub, "alex").await;
    let (server, targets) = game_server().await;
    let to = server.local_addr().unwrap().to_string();

    // one connection an address: the browser's, as the trusted proxy tells it
    let limits = Limits {
        max_per_ip: 1,
        up_packets: 5,
        ..Limits::default()
    };
    let gateway = hub_with_gateway(&hub, targets.clone(), limits).await;
    let behind = |address| [("x-forwarded-for", address)];
    let mut first = open_with(gateway, &to, Some(GAME_PAGE), &behind("198.51.100.1"))
        .await
        .unwrap();
    log_in(&mut first, &session).await;
    let mut again = open_with(gateway, &to, Some(GAME_PAGE), &behind("198.51.100.1"))
        .await
        .unwrap();
    assert_eq!(closed_with(&mut again).await, close::OVER_LIMIT);
    let mut neighbour = open_with(gateway, &to, Some(GAME_PAGE), &behind("198.51.100.2"))
        .await
        .unwrap();
    log_in(&mut neighbour, &session).await;

    // more datagrams in a second than its rate, in any second the burst falls on; the gateway
    // closes before the last ones
    for _ in 0..4 * limits.up_packets {
        let _ = first.send(Message::binary(b"spam".to_vec())).await;
    }
    assert_eq!(closed_with(&mut first).await, close::OVER_LIMIT);

    // the gateway full
    let limits = Limits {
        max_connections: 1,
        ..Limits::default()
    };
    let gateway = hub_with_gateway(&hub, targets, limits).await;
    let mut first = open(gateway, &to).await;
    log_in(&mut first, &session).await;
    let mut second = open_with(gateway, &to, Some(GAME_PAGE), &behind("198.51.100.3"))
        .await
        .unwrap();
    assert_eq!(closed_with(&mut second).await, close::OVER_LIMIT);
}

/// The bug: the gateway alone (`rustcraft-web-gateway`) wanting a database, or another first
/// message than the hub's.
#[tokio::test]
async fn the_gateway_alone_takes_any_session() {
    let (server, targets) = game_server().await;
    let to = server.local_addr().unwrap().to_string();
    let gateway = Arc::new(Gateway::new(
        Arc::new(WebOrigins::parse(["http://127.0.0.1:*"]).unwrap()),
        targets,
        Limits::default(),
    ));
    let app = gateway::routes(GatewayState {
        gateway: gateway.clone(),
        sessions: None,
        trusted_proxies: Arc::from([]),
    });
    let address = serve(app).await;
    let mut browser = open_with(address, &to, Some("http://127.0.0.1:8000"), &[])
        .await
        .unwrap();
    log_in(&mut browser, "anything").await;
    assert_eq!(gateway.open(), 1);
    browser
        .send(Message::binary(b"connect".to_vec()))
        .await
        .unwrap();
    let (datagram, from) = receive(&server).await;
    assert_eq!(datagram, b"connect");
    server.send_to(b"challenge", from).await.unwrap();
    assert_eq!(
        next(&mut browser).await,
        Message::binary(b"challenge".to_vec())
    );
}
