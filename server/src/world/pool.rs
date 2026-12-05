//! The threads the server makes and encodes its chunks on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Barrier, LazyLock, OnceLock};

use bevy::tasks::{TaskPool, TaskPoolBuilder};

/// Whether the server runs inside a client (a solo world), as the last server started said
/// (`set_integrated`).
static INTEGRATED: AtomicBool = AtomicBool::new(false);

/// Whether the generation threads of an integrated server keep the normal priority: in the tests
/// (`testing::generation_at_full_priority`), which have no player to give way to.
static FULL_PRIORITY: AtomicBool = AtomicBool::new(false);

/// The generation threads made from now on keep the normal priority, integrated or not.
pub(crate) fn keep_full_priority() {
    FULL_PRIORITY.store(true, Ordering::Relaxed);
}

/// How much the threads of the generation pool of an integrated server give way to the others
/// (their nice value on Linux): the client's main thread and render thread, which make each
/// frame, run first, and the generation takes the rest of the processor.
#[cfg(target_os = "linux")]
const INTEGRATED_GENERATION_NICE: i32 = 10;

/// Says that the server runs inside a client, the integrated server of a solo world, which
/// shares the processor with it: its pools are then smaller (`pool_threads`), and the threads
/// that generate the chunks give way to the client's. Each server says it when it starts; the
/// pools, made once at their first use, keep what the first server of the process said.
pub fn set_integrated(integrated: bool) {
    INTEGRATED.store(integrated, Ordering::Relaxed);
}

pub(crate) fn integrated() -> bool {
    INTEGRATED.load(Ordering::Relaxed)
}

/// Threads of each pool of the server. A dedicated server takes half the processor for each
/// (at most 16): a player who joins with a large render distance keeps the generation pool busy
/// for seconds. An integrated server takes a quarter for each (2 of 8 threads, at least 1),
/// leaving the client's main thread, its render thread and its meshing the rest: with half for
/// each, the generation of a render distance of 31 took every core and frames waited hundreds
/// of milliseconds for their thread.
pub(crate) fn pool_threads() -> usize {
    let share = if integrated() { 4 } else { 2 };
    std::thread::available_parallelism()
        .map_or(4, |n| n.get() / share)
        .clamp(1, 16)
}

/// The threads of the generation pool: those it was made with, by what the first server of the
/// process said (`set_integrated`), whatever the last one says; before, those it will be made
/// with.
pub(crate) fn generation_threads() -> usize {
    GENERATION_POOL
        .get()
        .map_or_else(pool_threads, TaskPool::thread_num)
}

/// The pool the server encodes chunks on: its own, not Bevy's compute pool, which an
/// integrated server shares with the client of its process. A thread of that pool waiting for a
/// task runs others meanwhile: a frame of the client would wait for the server's work, and the
/// server for the systems of the client.
pub(crate) fn server_pool() -> &'static TaskPool {
    static POOL: LazyLock<TaskPool> = LazyLock::new(|| {
        TaskPoolBuilder::new()
            .num_threads(pool_threads())
            .thread_name("Server Task Pool".to_string())
            .build()
    });
    &POOL
}

/// The pool the server loads and generates chunks on, in the background: apart from
/// `server_pool`, so that a tick encoding chunks does not wait behind the chunks being made. In
/// an integrated server its threads give way to the client's (`INTEGRATED_GENERATION_NICE`).
pub(crate) fn generation_pool() -> &'static TaskPool {
    GENERATION_POOL.get_or_init(|| {
        let builder = TaskPoolBuilder::new()
            .num_threads(pool_threads())
            .thread_name("Server Generation Pool".to_string());
        // Not in the tests, which have no player to give way to: on a machine loaded at the
        // normal priority, threads at 10 were left without a turn for minutes
        #[cfg(target_os = "linux")]
        let full_priority = cfg!(test) || FULL_PRIORITY.load(Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        let builder = if integrated() && !full_priority {
            builder.on_thread_spawn(|| {
                // this thread only: on Linux, a thread is a process of its own to setpriority
                let thread = rustix::thread::gettid();
                if let Err(err) =
                    rustix::process::setpriority_process(Some(thread), INTEGRATED_GENERATION_NICE)
                {
                    bevy::log::debug!("Could not lower the priority of a generation thread: {err}");
                }
            })
        } else {
            builder
        };
        builder.build()
    })
}

static GENERATION_POOL: OnceLock<TaskPool> = OnceLock::new();

/// Runs `run` once on each thread of the generation pool, in the background: each task waits for
/// as many as the pool has threads to be done, so that each lands on a thread of its own.
///
/// They wait at one barrier for the whole process, not one per call: with a barrier per call,
/// the tasks of two servers starting at once (the tests) took a thread each, all of them, and
/// waited for the rest of theirs forever, and the pool made no chunk any more. At one barrier,
/// whatever tasks hold the threads are let go together. Each call spawns as many tasks as the
/// pool has threads, so none is left waiting.
pub(crate) fn on_each_generation_thread(run: impl Fn() + Clone + Send + 'static) {
    let threads = generation_pool().thread_num();
    static BARRIER: LazyLock<Barrier> =
        LazyLock::new(|| Barrier::new(generation_pool().thread_num()));
    for _ in 0..threads {
        let run = run.clone();
        generation_pool()
            .spawn(async move {
                run();
                BARRIER.wait();
            })
            .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Several servers in one process (the tests, a world left as another opens) make their
    /// worldgen instances at once: the threads of the pool are not all taken waiting for each
    /// other, and the pool goes on making chunks.
    #[test]
    fn runs_on_each_thread_for_several_servers_at_once() {
        const SERVERS: usize = 8;
        let ran = Arc::new(AtomicUsize::new(0));
        let start = Arc::new(std::sync::Barrier::new(SERVERS));
        let servers: Vec<_> = (0..SERVERS)
            .map(|_| {
                let (ran, start) = (ran.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    on_each_generation_thread(move || {
                        ran.fetch_add(1, Ordering::Relaxed);
                        // the init of a worldgen mod
                        std::thread::sleep(Duration::from_millis(5));
                    });
                })
            })
            .collect();
        for server in servers {
            server.join().unwrap();
        }
        let threads = generation_pool().thread_num();
        let chunk = generation_pool().spawn(async { 42 });
        // A pool stuck waits forever: the deadline only ends the test. Other tests of the
        // process keep threads of the pool busy meanwhile, at a lower priority in an integrated
        // server, which a loaded machine left 10 s without a turn ("11 of 32 runs")
        let deadline = Instant::now() + Duration::from_secs(90);
        while !chunk.is_finished() || ran.load(Ordering::Relaxed) < SERVERS * threads {
            assert!(
                Instant::now() < deadline,
                "the generation pool is stuck: {} of {} runs, no chunk made",
                ran.load(Ordering::Relaxed),
                SERVERS * threads,
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(ran.load(Ordering::Relaxed), SERVERS * threads);
    }
}
