//! The command line and the secrets it points to.

use std::{
    fs,
    io::Write,
    net::SocketAddr,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use anyhow::{bail, Context};
use clap::{Args, Parser, Subcommand};
use ed25519_dalek::SigningKey;
use ipnet::IpNet;
use rand::rngs::OsRng;

#[derive(Parser)]
#[command(name = "rustcraft-hub", about = "The Rustcraft hub", version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Runs the hub.
    Serve(Box<ServeArgs>),
    /// Writes a new signing key (a hex seed) to a file readable by its owner only.
    GenerateKey {
        /// The file to create; it must not exist.
        path: PathBuf,
    },
    /// Administers accounts, on the database of the hub.
    Admin {
        #[command(flatten)]
        database: DatabaseArgs,
        #[command(subcommand)]
        command: AdminCommand,
    },
}

/// The accounts' admin commands.
#[derive(Subcommand)]
pub enum AdminCommand {
    /// Lists the accounts.
    Users,
    /// Gives a role: `host` with a quota of worlds, `admin`, or `moderator`.
    Grant {
        user: String,
        role: RoleArg,
        /// The number of worlds a host may own (only with `host`).
        #[arg(long)]
        realms: Option<i32>,
    },
    /// Takes a role away.
    Revoke { user: String, role: RoleArg },
    /// Locks an account out: its sessions and certificates are revoked.
    Suspend {
        user: String,
        /// Why; the player is told at login.
        #[arg(long)]
        reason: String,
    },
    /// Lets a suspended account log in again.
    Unsuspend { user: String },
    /// Sets a generated password, prints it once, and ends the sessions.
    ResetPassword { user: String },
    /// Lists the hosted worlds.
    Realms,
}

/// A role of the `account_roles` table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum RoleArg {
    Admin,
    Host,
    /// Logs in to the web admin to read the players and sanction them, and nothing else.
    Moderator,
}

/// Where the database is.
#[derive(Args)]
pub struct DatabaseArgs {
    /// The Postgres connection URL.
    #[arg(long, env = "HUB_DATABASE_URL", conflicts_with = "database_url_file")]
    pub database_url: Option<String>,
    /// A file holding the Postgres connection URL.
    #[arg(long, env = "HUB_DATABASE_URL_FILE")]
    pub database_url_file: Option<PathBuf>,
}

impl DatabaseArgs {
    /// The database URL, from the flag or from its file.
    pub fn database_url(&self) -> anyhow::Result<String> {
        match (&self.database_url, &self.database_url_file) {
            (Some(url), _) => Ok(url.clone()),
            (None, Some(path)) => read_secret(path),
            (None, None) => bail!("give --database-url or --database-url-file"),
        }
    }
}

#[derive(Args)]
pub struct ServeArgs {
    /// The address to listen on.
    #[arg(long, env = "HUB_LISTEN", default_value = "127.0.0.1:8080")]
    pub listen: SocketAddr,
    #[command(flatten)]
    pub database: DatabaseArgs,
    /// The public URL of the hub, written in certificates.
    #[arg(long, env = "HUB_PUBLIC_URL")]
    pub public_url: String,
    /// The file holding the hex seed of the signing key (see `generate-key`).
    #[arg(long, env = "HUB_SIGNING_KEY_FILE")]
    pub signing_key_file: PathBuf,
    /// A file holding the secret that keys the sign-up address hashes: at least 32 characters.
    #[arg(long, env = "HUB_IP_SECRET_FILE")]
    pub ip_secret_file: PathBuf,
    /// The name of the hub, shown to players.
    #[arg(long, env = "HUB_NAME", default_value = "Rustcraft")]
    pub name: String,
    /// Address ranges (comma-separated CIDRs) allowed more sign-ups, such as a school network.
    #[arg(long, env = "HUB_TRUSTED_RANGES", value_delimiter = ',')]
    pub trusted_ranges: Vec<IpNet>,
    /// Reverse proxies (comma-separated CIDRs) whose `X-Forwarded-For` gives the client's address.
    #[arg(
        long,
        env = "HUB_TRUSTED_PROXIES",
        value_delimiter = ',',
        default_value = "127.0.0.1/32,::1/128"
    )]
    pub trusted_proxies: Vec<IpNet>,
    /// The host players join the hosted worlds at.
    #[arg(long, env = "HUB_REALM_HOST", default_value = "play.rustcraft.dev")]
    pub realm_host: String,
    /// The host the hub probes the hosted worlds' status ports at; `--realm-host` by default.
    #[arg(long, env = "HUB_REALM_PROBE_HOST")]
    pub realm_probe_host: Option<String>,
    /// The game port of slot 0; slot n is at `base + 2n`. As the agent's `base_port`.
    #[arg(long, env = "HUB_REALM_BASE_PORT", default_value_t = 25000)]
    pub realm_base_port: u16,
    /// The number of slots of hosted worlds. As the agent's `slots`.
    #[arg(long, env = "HUB_REALM_SLOTS", default_value_t = 20)]
    pub realm_slots: u16,
    /// The most hosted worlds that run at once.
    #[arg(long, env = "HUB_MAX_RUNNING", default_value_t = 3)]
    pub max_running: u16,
    /// The most realms of the official network (lobbies and games) that run at once, besides
    /// the hosted worlds.
    #[arg(long, env = "HUB_NETWORK_MAX_RUNNING", default_value_t = crate::realms::NETWORK_MAX_RUNNING)]
    pub network_max_running: u16,
    /// The players a lobby of the network takes: the agent's `[profiles.lobby]` `max_players`.
    #[arg(long, env = "HUB_NETWORK_LOBBY_PLAYERS", default_value_t = crate::realms::LOBBY_PLAYERS)]
    pub network_lobby_players: u32,
    /// The games of the official network (`network.example.toml`); the example's when not given.
    #[arg(long, env = "HUB_NETWORK_CONFIG")]
    pub network_config: Option<PathBuf>,
    /// The Unix socket of the realm agent.
    #[arg(
        long,
        env = "HUB_AGENT_SOCKET",
        default_value = "/run/realm-agent/agent.sock"
    )]
    pub agent_socket: PathBuf,
    /// The built web admin (`web/admin`), served under `/admin/`; without it, there is none.
    #[arg(long, env = "HUB_ADMIN_DIR")]
    pub admin_dir: Option<PathBuf>,
    /// The folder shared with the machine's updater (`deploy/systemd/rustcraft-update.sh`): its
    /// `status.json`, and `request/`, where the hub asks for an update. Without it, the hub
    /// does not update itself.
    #[arg(long, env = "HUB_UPDATE_DIR")]
    pub update_dir: Option<PathBuf>,
    /// The socket of the machine's probe (`rustcraft-probe`, read only): its containers and
    /// their logs, disk, memory, sites and backups, for the web admin's Machine page. Without it,
    /// or without a probe behind it, the page says the probe is not installed.
    #[arg(long, env = "HUB_PROBE_SOCKET")]
    pub probe_socket: Option<PathBuf>,
    /// The origins (comma-separated) whose pages may read `GET /v1/status`, such as the site's.
    #[arg(
        long,
        env = "HUB_STATUS_ORIGINS",
        value_delimiter = ',',
        default_value = crate::status::DEFAULT_ORIGINS
    )]
    pub status_origins: Vec<String>,
    /// The address the relay of worlds opened to friends is announced at, `host:port` (its
    /// port as players reach it). Without it, there is no relay and `/v1/hosting` refuses.
    #[arg(long, env = "HUB_RELAY_PUBLIC")]
    pub relay_public: Option<String>,
    /// The UDP port the relay listens on, on every IPv4 address.
    #[arg(long, env = "HUB_RELAY_PORT", default_value_t = 24000)]
    pub relay_port: u16,
    /// The most sessions the relay holds at once.
    #[arg(long, env = "HUB_RELAY_MAX_SESSIONS", default_value_t = crate::hosting::relay::MAX_SESSIONS)]
    pub relay_max_sessions: usize,
    /// The folder of the performance telemetry's snapshots (full reports of the game). Without
    /// it, the hub takes no snapshot, and the rest of the telemetry still.
    #[arg(long, env = "HUB_TELEMETRY_DIR")]
    pub telemetry_dir: Option<PathBuf>,
    /// Where the worlds the accounts keep in the cloud are written (`/v1/cloud`); without it,
    /// the hub keeps none.
    #[arg(long, env = "HUB_CLOUD_DIR")]
    pub cloud_dir: Option<PathBuf>,
    /// The origins (comma-separated) of the pages of the browser game: they may call the game's
    /// routes from their site (CORS) and open the gateway. `scheme://host:*` takes any port of
    /// that host, for a local test.
    #[arg(
        long,
        env = "HUB_WEB_ORIGINS",
        value_delimiter = ',',
        default_value = crate::web::DEFAULT_ORIGINS
    )]
    pub web_origins: Vec<String>,
    /// What the gateway may reach besides the worlds and the relay (comma-separated `ip:port` or
    /// `ip:port-port`): for local tests only.
    #[arg(long, env = "HUB_GATEWAY_ALLOW", value_delimiter = ',')]
    pub gateway_allow: Vec<String>,
    #[command(flatten)]
    pub gateway: crate::gateway::LimitArgs,
}

/// Reads a one-line secret file, without the trailing whitespace.
pub fn read_secret(path: &Path) -> anyhow::Result<String> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(text.trim().to_owned())
}

/// Reads the hex seed of a signing key.
pub fn read_signing_key(path: &Path) -> anyhow::Result<SigningKey> {
    let seed = rustcraft_protocol::identity::key_from_hex(&read_secret(path)?)
        .with_context(|| format!("{} must hold 64 hex characters", path.display()))?;
    Ok(SigningKey::from_bytes(&seed))
}

/// Reads the secret of the sign-up hashes.
pub fn read_ip_secret(path: &Path) -> anyhow::Result<Vec<u8>> {
    let secret = read_secret(path)?;
    if secret.len() < 32 {
        bail!("{} must hold at least 32 characters", path.display());
    }
    Ok(secret.into_bytes())
}

/// Creates `path` with a new random key, mode 0600. It fails when the file exists.
pub fn generate_key(path: &Path) -> anyhow::Result<()> {
    let key = SigningKey::generate(&mut OsRng);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    writeln!(file, "{}", hex::encode(key.to_bytes()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hub-config-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn a_generated_key_is_private_and_reads_back() {
        let dir = dir();
        let path = dir.join("key");
        generate_key(&path).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let key = read_signing_key(&path).unwrap();
        assert_eq!(hex::encode(key.to_bytes()), read_secret(&path).unwrap());
        assert!(
            generate_key(&path).is_err(),
            "an existing key is never overwritten"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_short_ip_secret_is_refused() {
        let dir = dir();
        let path = dir.join("secret");
        fs::write(&path, "short\n").unwrap();
        assert!(read_ip_secret(&path).is_err());
        fs::write(&path, format!("{}\n", "a".repeat(32))).unwrap();
        assert_eq!(read_ip_secret(&path).unwrap().len(), 32);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_database_url_comes_from_the_flag_or_its_file() {
        let dir = dir();
        let path = dir.join("url");
        fs::write(&path, "postgres://db/hub\n").unwrap();
        let args = |url: Option<&str>, file: Option<&Path>| DatabaseArgs {
            database_url: url.map(str::to_owned),
            database_url_file: file.map(Path::to_owned),
        };
        assert_eq!(
            args(None, Some(&path)).database_url().unwrap(),
            "postgres://db/hub"
        );
        assert_eq!(
            args(Some("postgres://x"), None).database_url().unwrap(),
            "postgres://x"
        );
        assert!(args(None, None).database_url().is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
