//! Work a system starts, then takes back in a later frame once it is done (`spawn`, then
//! `poll_once` on the `Work`): the meshes of the chunks, the colours of the climate, the clouds.
//!
//! On the desktop it runs on the threads of the async compute pool. A page has one thread, on
//! which Bevy runs a task spawned there before the frame is shown (a microtask), however many
//! were spawned: in a flight over the terrain, the meshing of a frame took up to 170 ms there, and
//! the game ran at 12 frames a second. In a page the work waits in a queue instead, which each
//! frame runs for a slice of its time (`run_slice_system`), in the order it was spawned; a task
//! yields between its steps (`step`), for a slice to end there rather than after the whole task.

use std::future::Future;

/// Work being done, taken back with `poll_once` (`None` until it is done); dropped before it
/// starts, it never runs.
#[cfg(not(target_arch = "wasm32"))]
pub type Work<T> = bevy::tasks::Task<T>;
#[cfg(target_arch = "wasm32")]
pub type Work<T> = async_task::Task<T>;

/// Starts `future` beside the frames: on the async compute pool, or in a page's queue.
pub fn spawn<T: Send + 'static>(future: impl Future<Output = T> + Send + 'static) -> Work<T> {
    #[cfg(not(target_arch = "wasm32"))]
    return bevy::tasks::AsyncComputeTaskPool::get().spawn(future);
    #[cfg(target_arch = "wasm32")]
    return page::spawn(future);
}

/// Starts `future`, which other work waits for, beside the frames: on the IO task pool, whose
/// threads are idle in a game, or in a page's queue ahead of the work `spawn` started (the
/// chunks received, decoded before the meshes wait on them).
pub fn spawn_first<T: Send + 'static>(future: impl Future<Output = T> + Send + 'static) -> Work<T> {
    #[cfg(not(target_arch = "wasm32"))]
    return bevy::tasks::IoTaskPool::get().spawn(future);
    #[cfg(target_arch = "wasm32")]
    return page::spawn_first(future);
}

/// Where a task may stop for the frame in a page, between two steps of its work; nothing on the
/// desktop, where it goes on.
pub async fn step() {
    #[cfg(target_arch = "wasm32")]
    bevy::tasks::futures_lite::future::yield_now().await;
}

#[cfg(target_arch = "wasm32")]
pub use page::run_slice_system;

#[cfg(target_arch = "wasm32")]
mod page {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::future::Future;
    use std::time::Duration;

    use async_task::{Runnable, ScheduleInfo, WithInfo};
    use bevy::prelude::*;
    use web_time::Instant;

    use crate::world::arrival::Arriving;

    /// The time of a frame the queue runs for: what the frames of a world leave of their 16.7 ms
    /// at 60 frames a second, give or take a step of a task (a few milliseconds).
    const SLICE: Duration = Duration::from_millis(5);

    /// The time while the world is hidden for the player's arrival, when no frame is to be kept
    /// smooth: its meshes are made as soon as they can be. Under the 46 ms of sound the browser
    /// holds (cpal's buffer for WebAudio), so that a slice never lets it run dry.
    const ARRIVAL_SLICE: Duration = Duration::from_millis(30);

    type Queue = RefCell<VecDeque<Runnable>>;

    thread_local! {
        /// The steps to run, the next first.
        static QUEUE: Queue = const { RefCell::new(VecDeque::new()) };
        /// The steps of the work the rest waits for (`spawn_first`), run before those of `QUEUE`.
        static FIRST: Queue = const { RefCell::new(VecDeque::new()) };
    }

    pub(super) fn spawn<T: 'static>(
        future: impl Future<Output = T> + 'static,
    ) -> async_task::Task<T> {
        let (runnable, task) = async_task::spawn_local(
            future,
            WithInfo(|runnable, info| schedule(&QUEUE, runnable, info)),
        );
        runnable.schedule();
        task
    }

    pub(super) fn spawn_first<T: 'static>(
        future: impl Future<Output = T> + 'static,
    ) -> async_task::Task<T> {
        let (runnable, task) = async_task::spawn_local(
            future,
            WithInfo(|runnable, info| schedule(&FIRST, runnable, info)),
        );
        runnable.schedule();
        task
    }

    /// A task that yielded goes on first, for the work started first to be done first; a new
    /// one, or one woken by another, waits its turn.
    fn schedule(
        queue: &'static std::thread::LocalKey<Queue>,
        runnable: Runnable,
        info: ScheduleInfo,
    ) {
        queue.with_borrow_mut(|queue| {
            if info.woken_while_running {
                queue.push_front(runnable);
            } else {
                queue.push_back(runnable);
            }
        });
    }

    /// Runs the steps waiting, for a slice of the frame, at least one.
    pub fn run_slice_system(arriving: Option<Res<Arriving>>) {
        let slice = if arriving.is_some() {
            ARRIVAL_SLICE
        } else {
            SLICE
        };
        let start = Instant::now();
        while let Some(runnable) = FIRST
            .with_borrow_mut(VecDeque::pop_front)
            .or_else(|| QUEUE.with_borrow_mut(VecDeque::pop_front))
        {
            runnable.run();
            if start.elapsed() >= slice {
                break;
            }
        }
    }
}
