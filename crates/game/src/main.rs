//! The game: the client, with the server it runs solo worlds on.

fn main() {
    // the commit the game was built from (`build.rs`), which the libraries do not embed: a commit
    // would rebuild them
    let dirty = env!("RUSTCRAFT_DIRTY") == "1";
    client::set_build(env!("RUSTCRAFT_COMMIT"), env!("RUSTCRAFT_BRANCH"), dirty);
    server::set_build(env!("RUSTCRAFT_VERSION"), env!("RUSTCRAFT_COMMIT"), dirty);
    // the version of its channel and its notes (`build.rs`), for the menus
    client::set_release(
        env!("RUSTCRAFT_VERSION"),
        env!("RUSTCRAFT_CHANNEL"),
        include_str!(concat!(env!("OUT_DIR"), "/release-notes.md")),
    );
    client::local_server::install(client::local_server::LocalServer {
        run: server::init,
        run_parked: server::init_parked,
        run_bench: server::bench::run,
        take_perf: server::perf::take,
        pending_slow_samples: server::perf::pending_slow_samples,
        threads: server::perf::threads,
    });
    client::run();
}
