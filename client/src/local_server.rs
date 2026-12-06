//! The server a solo world runs on, in a thread of the game's process. The client does not depend
//! on the `server` crate: the game's binary (`crates/game`) hands its functions over before the
//! game starts (`install`). So the client builds beside the server rather than after it, and an
//! edit of the server does not rebuild the client. What they exchange besides is in `shared`:
//! the server's config (`GameServerConfig`), its measures (`shared::perf::server`) and the files
//! of a world (`shared::world::meta`).
//!
//! The client's tests take the `server` crate as a dev-dependency and install it themselves.

use std::net::UdpSocket;
use std::sync::OnceLock;

use shared::perf::server::{ServerPerf, ServerThreads, SlowLoop, SlowTick};
use shared::{GameFolderPaths, GameServerConfig, ServerPark};

/// The functions of the server the game embeds.
pub struct LocalServer {
    /// Runs a server on `socket` until it stops (`server::init`).
    pub run: fn(UdpSocket, GameServerConfig, GameFolderPaths) -> Result<(), String>,
    /// Runs a server prepared before its player chose to play (`server::init_parked`): it waits
    /// for `ServerPark::claim` before it writes or ticks, and stops on `ServerPark::discard`.
    pub run_parked:
        fn(UdpSocket, GameServerConfig, GameFolderPaths, ServerPark) -> Result<(), String>,
    /// Runs a server of the bench on `socket` for a game until it stops (`server::bench::run`).
    pub run_bench: fn(UdpSocket, GameServerConfig, GameFolderPaths, &str) -> Result<(), String>,
    /// What it measured since the last call (`server::perf::take`).
    pub take_perf: fn() -> ServerPerf,
    /// Its slow ticks and loops not taken yet (`server::perf::pending_slow_samples`).
    pub pending_slow_samples: fn() -> (Vec<SlowTick>, Vec<SlowLoop>),
    /// The threads of its pools (`server::perf::threads`).
    pub threads: fn() -> ServerThreads,
}

static LOCAL_SERVER: OnceLock<LocalServer> = OnceLock::new();

/// Hands the client the server it runs solo worlds on: once, before `crate::run`.
pub fn install(server: LocalServer) {
    if LOCAL_SERVER.set(server).is_err() {
        panic!("the local server is installed once");
    }
}

fn get() -> &'static LocalServer {
    #[cfg(test)]
    return LOCAL_SERVER.get_or_init(|| LocalServer {
        run: server::init,
        run_parked: server::init_parked,
        run_bench: server::bench::run,
        take_perf: server::perf::take,
        pending_slow_samples: server::perf::pending_slow_samples,
        threads: server::perf::threads,
    });
    #[cfg(not(test))]
    LOCAL_SERVER
        .get()
        .expect("the game's binary installs the local server (crates/game)")
}

/// Runs a server on `socket` until it stops, on the calling thread.
pub fn run(
    socket: UdpSocket,
    config: GameServerConfig,
    paths: GameFolderPaths,
) -> Result<(), String> {
    (get().run)(socket, config, paths)
}

/// Runs a server on `socket` that waits for its park (`ServerPark`) to be claimed, on the
/// calling thread.
pub fn run_parked(
    socket: UdpSocket,
    config: GameServerConfig,
    paths: GameFolderPaths,
    park: ServerPark,
) -> Result<(), String> {
    (get().run_parked)(socket, config, paths, park)
}

/// Runs a server of the bench on `socket` for the network pack `game` until it stops, on the
/// calling thread.
pub fn run_bench(
    socket: UdpSocket,
    config: GameServerConfig,
    paths: GameFolderPaths,
    game: &str,
) -> Result<(), String> {
    (get().run_bench)(socket, config, paths, game)
}

/// What the server measured since the last call.
pub fn take_perf() -> ServerPerf {
    (get().take_perf)()
}

/// The slow ticks and loops of the server not taken yet.
pub fn pending_slow_samples() -> (Vec<SlowTick>, Vec<SlowLoop>) {
    (get().pending_slow_samples)()
}

/// The threads of the server's pools.
pub fn threads() -> ServerThreads {
    (get().threads)()
}
