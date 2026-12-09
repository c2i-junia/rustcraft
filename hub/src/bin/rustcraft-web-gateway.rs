//! The gateway of the browser game alone (hub/README.md, "The browser game"), with no database:
//! to play the game in a browser against a server run on this machine. It reads the first
//! message, `{"session": …}`, as the hub's gateway does, and takes any session.
//!
//!   cargo run --bin rustcraft-web-gateway -- --listen 127.0.0.1:8090 --allow 127.0.0.1:8000

use std::{net::SocketAddr, sync::Arc};

use clap::Parser;
use rustcraft_hub::{
    gateway::{self, Gateway, GatewayState, LimitArgs, Targets},
    web::WebOrigins,
};
use tracing_subscriber::EnvFilter;

/// The pages it takes by default: those of this machine, on any port.
const LOCAL_ORIGINS: &str = "http://localhost:*,http://127.0.0.1:*,http://[::1]:*";

#[derive(Parser)]
#[command(
    name = "rustcraft-web-gateway",
    about = "The gateway of the browser game alone, for local tests: no database, any session",
    version
)]
struct Cli {
    /// The address to listen on.
    #[arg(long, default_value = "127.0.0.1:8090")]
    listen: SocketAddr,
    /// The game servers the browser may reach (comma-separated `ip:port` or `ip:port-port`).
    #[arg(long, value_delimiter = ',', required = true)]
    allow: Vec<String>,
    /// The origins of the pages that may open it (comma-separated; `scheme://host:*` takes any
    /// port of that host).
    #[arg(long, value_delimiter = ',', default_value = LOCAL_ORIGINS)]
    origins: Vec<String>,
    #[command(flatten)]
    limits: LimitArgs,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "debug".into()))
        .init();
    let cli = Cli::parse();
    let targets = Targets::default().with_allowed(gateway::parse_allowed_list(&cli.allow)?);
    let gateway = Arc::new(Gateway::new(
        Arc::new(WebOrigins::parse(&cli.origins)?),
        targets,
        cli.limits.limits()?,
    ));
    let app = gateway::routes(GatewayState {
        gateway,
        sessions: None,
        trusted_proxies: Arc::from([]),
    });
    let listener = tokio::net::TcpListener::bind(cli.listen).await?;
    tracing::info!(
        url = %format!("ws://{}/v1/gateway?to=<ip:port>", listener.local_addr()?),
        allow = %cli.allow.join(","),
        "the gateway is up"
    );
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
