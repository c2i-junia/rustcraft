use std::{os::unix::fs::PermissionsExt, path::PathBuf, sync::Arc};

use anyhow::Context;
use clap::Parser;
use rustcraft_probe::{
    api::{self, Probe},
    docker::Docker,
    sites::{Sites, DEFAULT_SITES},
};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "rustcraft-probe",
    about = "Tells the Rustcraft hub how its machine is: containers, logs, disk, memory, sites, backups. Read only.",
    version
)]
struct Cli {
    /// The socket it serves on; the hub's container mounts its folder.
    #[arg(
        long,
        env = "PROBE_SOCKET",
        default_value = "/run/rustcraft-probe/probe.sock"
    )]
    socket: PathBuf,
    /// Docker's socket.
    #[arg(
        long,
        env = "PROBE_DOCKER_SOCKET",
        default_value = "/var/run/docker.sock"
    )]
    docker_socket: PathBuf,
    /// The folder of the database's dumps.
    #[arg(
        long,
        env = "PROBE_BACKUPS",
        default_value = "/var/backups/rustcraft-hub"
    )]
    backups: PathBuf,
    /// A folder on the partition whose space it tells: Docker's data.
    #[arg(long, env = "PROBE_DISK", default_value = "/var/lib/docker")]
    disk: PathBuf,
    /// The sites it asks every minute (repeat it; comma-separated in the environment).
    #[arg(long = "site", env = "PROBE_SITES", value_delimiter = ',')]
    sites: Vec<String>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let cli = Cli::parse();
    let sites = Sites::default();
    sites.spawn(if cli.sites.is_empty() {
        DEFAULT_SITES
            .iter()
            .map(|site| (*site).to_owned())
            .collect()
    } else {
        cli.sites
    });
    let probe = Arc::new(Probe::new(
        Docker::new(cli.docker_socket),
        sites,
        cli.backups,
        cli.disk,
    ));

    // a socket left by a run that was killed
    if let Err(error) = std::fs::remove_file(&cli.socket) {
        if error.kind() != std::io::ErrorKind::NotFound {
            return Err(error).context("cannot remove the old socket");
        }
    }
    let listener = tokio::net::UnixListener::bind(&cli.socket)
        .with_context(|| format!("cannot listen on {}", cli.socket.display()))?;
    // its owner and group (the hub's, by the unit's Group=) only
    std::fs::set_permissions(&cli.socket, std::fs::Permissions::from_mode(0o660))?;
    tracing::info!(socket = %cli.socket.display(), "the probe is up");
    axum::serve(listener, api::router(probe)).await?;
    Ok(())
}
