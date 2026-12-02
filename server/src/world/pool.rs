//! The threads the server makes and encodes its chunks on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

use bevy::tasks::{TaskPool, TaskPoolBuilder};

/// Whether the server runs inside a client (a solo world), as the last server started said
/// (`set_integrated`).
static INTEGRATED: AtomicBool = AtomicBool::new(false);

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

/// The threads of the generation pool.
pub(crate) fn generation_threads() -> usize {
    pool_threads()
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
    static POOL: LazyLock<TaskPool> = LazyLock::new(|| {
        let builder = TaskPoolBuilder::new()
            .num_threads(pool_threads())
            .thread_name("Server Generation Pool".to_string());
        #[cfg(target_os = "linux")]
        let builder = if integrated() {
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
    });
    &POOL
}
