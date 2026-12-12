//! A router over a fresh database, dropped with the `TestHub` when the test passes. A failing
//! test leaves it behind (the Cranelift dev build runs no cleanup on a panic), and the next run
//! drops it.

// Each test file uses some of the helpers only.
#![allow(dead_code)]

pub mod seed;

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request, Response},
    Router,
};
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use rustcraft_agent_protocol::{RealmState, Request as AgentRequest, Response as AgentResponse};
use rustcraft_hub::{
    gateway::{Gateway, Targets},
    github::GitHub,
    migrate,
    realms::{
        agent::{AgentFuture, RealmAgent},
        probe::{ProbeFuture, StatusProbe},
        Hosting,
    },
    router,
    web::WebOrigins,
    AppState,
};
use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions},
    Connection, PgConnection,
};
use tokio::sync::Notify;
use tower::ServiceExt;
use uuid::Uuid;

/// The host the test hub gives for its worlds.
pub const REALM_HOST: &str = "play.example";
/// The relay's address of [`TestHub::start_with_relay`].
pub const RELAY_PUBLIC: &str = "relay.example:24000";
/// The game port of slot 0 of the test hub.
pub const BASE_PORT: u16 = 25000;
/// The slots of the test hub, and how many worlds it runs at once.
pub const SLOTS: u16 = 4;
pub const MAX_RUNNING: u16 = 3;

/// An agent that keeps the containers in a map and records the requests.
#[derive(Default)]
pub struct FakeAgent {
    pub requests: Mutex<Vec<AgentRequest>>,
    pub containers: Mutex<HashMap<Uuid, RealmState>>,
    /// The answer to every `start`, instead of starting.
    pub start_answer: Mutex<Option<AgentResponse>>,
    /// The answer to every `stop`, instead of stopping.
    pub stop_answer: Mutex<Option<AgentResponse>>,
    /// When set, the next `status` notifies the first and waits for the second before it
    /// reads the containers.
    pub status_gate: Mutex<Option<(Arc<Notify>, Arc<Notify>)>>,
}

impl FakeAgent {
    pub fn requests(&self) -> Vec<AgentRequest> {
        self.requests.lock().unwrap().clone()
    }

    pub fn container(&self, realm: Uuid) -> RealmState {
        let containers = self.containers.lock().unwrap();
        containers
            .get(&realm)
            .copied()
            .unwrap_or(RealmState::Absent)
    }

    pub fn set_container(&self, realm: Uuid, state: RealmState) {
        self.containers.lock().unwrap().insert(realm, state);
    }
}

impl RealmAgent for FakeAgent {
    fn call(&self, request: AgentRequest) -> AgentFuture<'_> {
        self.requests.lock().unwrap().push(request.clone());
        if let AgentRequest::Status { realm } = request {
            if let Some((reached, release)) = self.status_gate.lock().unwrap().take() {
                return Box::pin(async move {
                    reached.notify_one();
                    release.notified().await;
                    Ok(AgentResponse::Status {
                        state: self.container(realm),
                    })
                });
            }
        }
        let mut containers = self.containers.lock().unwrap();
        let response = match request {
            AgentRequest::Start { realm, .. } => match self.start_answer.lock().unwrap().clone() {
                Some(answer) => answer,
                None => {
                    containers.insert(realm, RealmState::Running);
                    AgentResponse::Done
                }
            },
            AgentRequest::Stop { realm } => match self.stop_answer.lock().unwrap().clone() {
                Some(answer) => answer,
                None => {
                    containers.remove(&realm);
                    AgentResponse::Done
                }
            },
            AgentRequest::Archive { realm } => {
                containers.remove(&realm);
                AgentResponse::Done
            }
            AgentRequest::Status { realm } => AgentResponse::Status {
                state: containers
                    .get(&realm)
                    .copied()
                    .unwrap_or(RealmState::Absent),
            },
            AgentRequest::Purge => AgentResponse::Purged {
                volumes: Vec::new(),
            },
        };
        Box::pin(async move { Ok(response) })
    }
}

/// Worlds that answer on their status port, with their players, by status port.
#[derive(Default)]
pub struct FakeProbe {
    pub players: Mutex<HashMap<u16, u32>>,
}

impl FakeProbe {
    /// Makes the world of `slot` answer with `players`, or stop answering.
    pub fn answer(&self, slot: u16, players: Option<u32>) {
        let port = BASE_PORT + 2 * slot + 1;
        let mut answers = self.players.lock().unwrap();
        match players {
            Some(players) => answers.insert(port, players),
            None => answers.remove(&port),
        };
    }
}

impl StatusProbe for FakeProbe {
    fn players(&self, port: u16) -> ProbeFuture<'_> {
        let players = self.players.lock().unwrap().get(&port).copied();
        Box::pin(async move { players })
    }
}

pub struct TestHub {
    pub app: Router,
    pub state: AppState,
    pub agent: Arc<FakeAgent>,
    pub probe: Arc<FakeProbe>,
    admin_options: PgConnectOptions,
    database: String,
}

impl TestHub {
    /// Clones a migrated template database on `HUB_TEST_DATABASE_URL` and builds the router.
    /// The database is dropped with the `TestHub`. The first one of a process
    /// also drops the databases that earlier, failed runs left.
    pub async fn start() -> Self {
        Self::start_with(|_| {}).await
    }

    /// As [`TestHub::start`], with the hosting `configure` changes, such as the network's budget
    /// or its seasons (none by default).
    pub async fn start_with(configure: impl FnOnce(&mut Hosting)) -> Self {
        Self::start_full(configure, Default::default()).await
    }

    /// As [`TestHub::start`], with a relay announced at [`RELAY_PUBLIC`] and its UDP socket
    /// not bound: the tests drive its sessions with `state.relay.with_sessions`.
    pub async fn start_with_relay() -> Self {
        let relay = rustcraft_hub::hosting::Relay::new(Some(rustcraft_hub::hosting::RelayConfig {
            public: RELAY_PUBLIC.into(),
            max_sessions: 50,
        }));
        Self::start_full(|_| {}, Arc::new(relay)).await
    }

    async fn start_full(
        configure: impl FnOnce(&mut Hosting),
        relay: Arc<rustcraft_hub::hosting::Relay>,
    ) -> Self {
        let url = std::env::var("HUB_TEST_DATABASE_URL")
            .expect("HUB_TEST_DATABASE_URL is not set: run hub/scripts/test-db.sh start");
        let admin_options: PgConnectOptions = url.parse().unwrap();
        let process = format!("hub_test_{}_", std::process::id());
        let database = format!("{process}{}", uuid::Uuid::new_v4().simple());
        let mut admin = PgConnection::connect_with(&admin_options).await.unwrap();
        static CLEANED: AtomicBool = AtomicBool::new(false);
        if !CLEANED.swap(true, Ordering::SeqCst) {
            drop_stale_databases(&mut admin, &process).await;
        }
        let template = migrated_template(&mut admin, &admin_options).await;
        sqlx::query(&format!("CREATE DATABASE {database} TEMPLATE {template}"))
            .execute(&mut admin)
            .await
            .unwrap();
        let db = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(admin_options.clone().database(&database))
            .await
            .unwrap();
        let agent = Arc::new(FakeAgent::default());
        let probe = Arc::new(FakeProbe::default());
        let mut realms = Hosting::new(
            agent.clone(),
            probe.clone(),
            REALM_HOST.into(),
            BASE_PORT,
            SLOTS,
            MAX_RUNNING,
        )
        .unwrap();
        // no season, so that what a round gives does not hang on the day the tests run: the
        // tests of the seasons set their own
        realms.games.edit().seasons.clear();
        // a request for a place answers at once that an instance starts: the tests of the wait
        // set their own
        realms.place_wait = std::time::Duration::ZERO;
        configure(&mut realms);
        // the gateway reaches the worlds on this machine
        let web_origins = Arc::new(WebOrigins::default());
        let gateway = Arc::new(Gateway::new(
            web_origins.clone(),
            Targets::default().with_worlds(
                &realms.host,
                "127.0.0.1",
                realms.base_port,
                realms.slots,
            ),
            Default::default(),
        ));
        let state = AppState {
            db,
            name: "Test hub".into(),
            public_url: "https://hub.example".into(),
            signing_key: Arc::new(SigningKey::generate(&mut OsRng)),
            ip_secret: Arc::from(vec![7u8; 32]),
            trusted_ranges: Arc::from([]),
            trusted_proxies: Arc::from([
                "127.0.0.1/32".parse().unwrap(),
                "::1/128".parse().unwrap(),
            ]),
            hasher: Default::default(),
            logins: Default::default(),
            admin_logins: Default::default(),
            signups: Default::default(),
            certificates: Default::default(),
            friends: Default::default(),
            realms: Arc::new(realms),
            admin_ui: None,
            updates: None,
            live: Default::default(),
            status: Default::default(),
            // never GitHub: the tests run offline
            github: Arc::new(GitHub::offline()),
            relay,
            // no probe: the machine says it is not installed
            probe: Default::default(),
            // the snapshots in a folder of this test's own, removed with it
            telemetry: Arc::new(rustcraft_hub::telemetry::Telemetry::new(Some(
                std::env::temp_dir().join(format!("{database}-telemetry")),
            ))),
            habitants: Default::default(),
            packs: Default::default(),
            web_origins,
            gateway,
            // the worlds in a folder of this test's own
            cloud: Arc::new(rustcraft_hub::cloud::Cloud::new(Some(
                std::env::temp_dir().join(format!("{database}-cloud")),
            ))),
        };
        Self {
            app: router(state.clone()),
            state,
            agent,
            probe,
            admin_options,
            database,
        }
    }

    /// Keeps the database as `name` (dropping an older one of that name) and the snapshots in
    /// their folder, instead of dropping them: to serve them with a hub run by hand.
    pub async fn keep_as(self, name: &str) -> std::path::PathBuf {
        let dir = self.state.telemetry.dir.clone().unwrap();
        self.state.db.close().await;
        let mut admin = PgConnection::connect_with(&self.admin_options)
            .await
            .unwrap();
        sqlx::query(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"))
            .execute(&mut admin)
            .await
            .unwrap();
        sqlx::query(&format!(
            "ALTER DATABASE {} RENAME TO {name}",
            self.database
        ))
        .execute(&mut admin)
        .await
        .unwrap();
        std::mem::forget(self);
        dir
    }

    pub async fn get(&self, path: &str) -> Response<Body> {
        let request = Request::get(path).body(Body::empty()).unwrap();
        self.app.clone().oneshot(request).await.unwrap()
    }

    /// A GET with this `Authorization` header.
    pub async fn get_with(&self, path: &str, authorization: &str) -> Response<Body> {
        let request = Request::get(path)
            .header(header::AUTHORIZATION, authorization)
            .body(Body::empty())
            .unwrap();
        self.app.clone().oneshot(request).await.unwrap()
    }

    /// A request from the TCP peer `peer` (such as `"203.0.113.1:4000"`), with a JSON body and a
    /// bearer token when given.
    pub async fn send(
        &self,
        method: &str,
        path: &str,
        peer: &str,
        token: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> Response<Body> {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let mut request = match body {
            Some(body) => request
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string())),
            None => request.body(Body::empty()),
        }
        .unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
        self.app.clone().oneshot(request).await.unwrap()
    }
}

/// A template is shared by test binaries with identical migrations. Different revisions
/// can test against the same Postgres without copying each other's schema.
async fn migrated_template(admin: &mut PgConnection, options: &PgConnectOptions) -> &'static str {
    static TEMPLATE: OnceLock<(i64, String)> = OnceLock::new();
    let (key, name) = TEMPLATE.get_or_init(|| {
        let mut hash = DefaultHasher::new();
        options.get_username().hash(&mut hash);
        for migration in sqlx::migrate!("./migrations").iter() {
            migration.version.hash(&mut hash);
            migration.checksum.hash(&mut hash);
        }
        let hash = hash.finish();
        (hash as i64, format!("hub_template_{hash:016x}"))
    });

    let ready = "SELECT NOT datallowconn FROM pg_database WHERE datname::text = $1";
    if sqlx::query_scalar::<_, bool>(ready)
        .bind(name)
        .fetch_optional(&mut *admin)
        .await
        .unwrap()
        == Some(true)
    {
        return name;
    }

    // CREATE DATABASE needs its own transaction. The session lock covers creation, migration
    // and publication. If the builder dies, the next holder discards the incomplete template.
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(key)
        .execute(&mut *admin)
        .await
        .unwrap();
    let prepared = sqlx::query_scalar::<_, bool>(ready)
        .bind(name)
        .fetch_optional(&mut *admin)
        .await
        .unwrap();
    if prepared != Some(true) {
        sqlx::query(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"))
            .execute(&mut *admin)
            .await
            .unwrap();
        sqlx::query(&format!("CREATE DATABASE {name}"))
            .execute(&mut *admin)
            .await
            .unwrap();
        let db = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(options.clone().database(name))
            .await
            .unwrap();
        migrate(&db).await.unwrap();
        db.close().await;
        sqlx::query(&format!("ALTER DATABASE {name} ALLOW_CONNECTIONS false"))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(key)
        .execute(&mut *admin)
        .await
        .unwrap();

    name
}

/// Drops the test databases of other processes that nobody is connected to.
async fn drop_stale_databases(admin: &mut PgConnection, ours: &str) {
    let stale: Vec<String> = sqlx::query_scalar(
        "SELECT datname::text FROM pg_database d \
         WHERE starts_with(datname, 'hub_test_') AND NOT starts_with(datname, $1) \
         AND NOT EXISTS (SELECT 1 FROM pg_stat_activity a WHERE a.datname = d.datname)",
    )
    .bind(ours)
    .fetch_all(&mut *admin)
    .await
    .unwrap();
    for database in stale {
        // Another run may have connected to it since: then it stays.
        let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{database}\""))
            .execute(&mut *admin)
            .await;
    }
}

impl Drop for TestHub {
    fn drop(&mut self) {
        if let Some(dir) = &self.state.telemetry.dir {
            let _ = std::fs::remove_dir_all(dir);
        }
        let options = self.admin_options.clone();
        let sql = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.database);
        // A thread of its own, because a test's runtime cannot block on this.
        let _ = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let mut admin = PgConnection::connect_with(&options).await.unwrap();
                    sqlx::query(&sql).execute(&mut admin).await.unwrap();
                })
        })
        .join();
    }
}
