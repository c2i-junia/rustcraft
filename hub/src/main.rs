use std::{future::IntoFuture, net::SocketAddr, sync::Arc, time::Duration};

use clap::Parser;
use rustcraft_hub::{
    admin,
    admin_web::files::AdminUi,
    config::{self, Cli, Command, ServeArgs},
    connect, deployments,
    gateway::{self, Gateway, Targets},
    github::GitHub,
    hosting::{self, Relay, RelayConfig},
    live,
    machine::Probe,
    maintenance, network, presence,
    realms::{
        agent::SocketAgent,
        monitor::{self, Timings},
        probe::UdpProbe,
        Hosting,
    },
    router,
    status::PublicStatus,
    telemetry::{self, Telemetry},
    update::Updates,
    web::WebOrigins,
    AppState,
};
use tokio::{
    signal::unix::{signal, SignalKind},
    sync::Notify,
};
use tracing_subscriber::EnvFilter;

/// How long the requests under way may take to end once the hub is asked to stop (`docker
/// stop`, as an update restarts it): it takes no new one meanwhile, and stops at the end of it
/// however many are left.
const STOP_GRACE: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    match Cli::parse().command {
        Command::Serve(args) => serve(*args).await,
        Command::Admin { database, command } => {
            let db = connect(&database.database_url()?).await?;
            println!("{}", admin::run(&db, command).await?);
            Ok(())
        }
        Command::GenerateKey { path } => {
            config::generate_key(&path)?;
            println!("Wrote a new signing key to {}", path.display());
            Ok(())
        }
    }
}

async fn serve(args: ServeArgs) -> anyhow::Result<()> {
    // Bound first, so that a request that comes while the hub starts waits for it rather than
    // finds no one: as an update restarts it, Caddy's requests reach the port as soon as the
    // container runs (hub/README.md, step 8)
    let listener = tokio::net::TcpListener::bind(args.listen).await?;
    let signing_key = config::read_signing_key(&args.signing_key_file)?;
    let ip_secret = config::read_ip_secret(&args.ip_secret_file)?;
    let admin_ui = args.admin_dir.map(AdminUi::load).transpose()?;
    let db = connect(&args.database.database_url()?).await?;
    let web_origins = Arc::new(WebOrigins::parse(&args.web_origins)?);
    let gateway_limits = args.gateway.limits()?;
    let gateway_allowed = gateway::parse_allowed_list(&args.gateway_allow)?;
    let probe_host = args
        .realm_probe_host
        .unwrap_or_else(|| args.realm_host.clone());
    let mut realms = Hosting::new(
        Arc::new(SocketAgent::new(args.agent_socket)),
        Arc::new(UdpProbe {
            host: probe_host.clone(),
            timeout: Duration::from_secs(2),
        }),
        args.realm_host,
        args.realm_base_port,
        args.realm_slots,
        args.max_running,
    )?;
    realms.ips = network::netcode::resolve(&realms.host).await;
    realms.network_max_running = args.network_max_running;
    realms.lobby_players = args.network_lobby_players;
    if let Some(path) = &args.network_config {
        *realms.games.edit() = network::Catalogue::load(path)?;
    }
    let relay = match &args.relay_public {
        Some(public) => Some(RelayConfig {
            public: hosting::parse_public(public)?,
            max_sessions: args.relay_max_sessions,
        }),
        None => {
            tracing::info!("no --relay-public: worlds cannot be opened to friends");
            None
        }
    };
    let relay = Arc::new(Relay::new(relay));
    if relay.public().is_some() {
        hosting::server::spawn(relay.clone(), hosting::listen_address(args.relay_port)).await?;
    }
    // The browser reaches the worlds as the probes do, and the relay on this machine.
    let mut targets = Targets::default()
        .with_worlds(&realms.host, &probe_host, realms.base_port, realms.slots)
        .with_allowed(gateway_allowed);
    if let Some(public) = relay.public() {
        targets = targets.with_relay(public, SocketAddr::from(([127, 0, 0, 1], args.relay_port)));
    }
    let gateway = Arc::new(Gateway::new(web_origins.clone(), targets, gateway_limits));
    let state = AppState {
        db,
        name: args.name.as_str().into(),
        public_url: args.public_url.trim_end_matches('/').into(),
        signing_key: Arc::new(signing_key),
        ip_secret: ip_secret.into(),
        trusted_ranges: args.trusted_ranges.into(),
        trusted_proxies: args.trusted_proxies.into(),
        hasher: Default::default(),
        logins: Default::default(),
        admin_logins: Default::default(),
        signups: Default::default(),
        certificates: Default::default(),
        friends: Default::default(),
        realms: Arc::new(realms),
        admin_ui: admin_ui.map(Arc::new),
        updates: args.update_dir.map(|dir| Arc::new(Updates::new(dir))),
        live: Default::default(),
        status: Arc::new(PublicStatus::new(args.status_origins)),
        github: Arc::new(GitHub::default()),
        relay,
        probe: Arc::new(Probe::new(args.probe_socket)),
        telemetry: Arc::new(Telemetry::new(args.telemetry_dir)),
        habitants: Default::default(),
        packs: Default::default(),
        web_origins,
        gateway,
        cloud: Arc::new(rustcraft_hub::cloud::Cloud::new(args.cloud_dir)),
    };
    // the network's configuration: its last version, or the file's as the first one
    network::versions::init(&state).await?;
    // the relay's limits an admin set, over the command line's
    hosting::limits::load(&state.db, &state.relay).await?;
    // this hub's commit and protocol, for the history of deployments
    deployments::init(&state.db).await?;
    maintenance::spawn(state.clone());
    monitor::spawn(state.clone(), Timings::default());
    presence::spawn(state.clone());
    telemetry::spawn(state.clone());
    live::spawn_update_watch(state.clone());
    tracing::info!(listen = %args.listen, "the hub is up");
    let live = state.live.clone();
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    let stopping = Arc::new(Notify::new());
    let server = axum::serve(listener, app).with_graceful_shutdown({
        let stopping = stopping.clone();
        async move {
            stop_asked().await;
            tracing::info!("asked to stop: ending the requests under way");
            // the web admin's streams never end by themselves
            live.close();
            stopping.notify_one();
        }
    });
    tokio::select! {
        result = server.into_future() => result?,
        () = async {
            stopping.notified().await;
            tokio::time::sleep(STOP_GRACE).await;
        } => tracing::warn!("requests still under way {STOP_GRACE:?} after the stop was asked"),
    }
    tracing::info!("the hub stopped");
    Ok(())
}

/// SIGTERM, which `docker stop` sends, or Ctrl-C.
async fn stop_asked() {
    let terminate = async {
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                terminate.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = terminate => {}
    }
}
