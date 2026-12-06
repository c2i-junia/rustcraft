//! The game: the client, with the server it runs solo worlds on.

fn main() {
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
