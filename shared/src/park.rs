//! A solo server started before its player chose to play (speculative preloading): the client
//! starts the server of the selected world while the player is still in the menus, and the
//! server, once ready, waits before its first tick until the client claims it (Play) or discards
//! it (another world chosen, the menu left). A discarded server stops without having written
//! anything.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// How often a parked server looks whether it was claimed or discarded.
const POLL: Duration = Duration::from_millis(2);

/// The flags a parked server and the client that started it share.
#[derive(Clone, Debug, Default)]
pub struct ServerPark(Arc<Flags>);

#[derive(Debug, Default)]
struct Flags {
    ready: AtomicBool,
    claimed: AtomicBool,
    discarded: AtomicBool,
}

impl ServerPark {
    /// The player plays the world: the server runs.
    pub fn claim(&self) {
        self.0.claimed.store(true, Ordering::Release);
    }

    /// The world will not be played: the server stops, writing nothing.
    pub fn discard(&self) {
        self.0.discarded.store(true, Ordering::Release);
    }

    pub fn is_discarded(&self) -> bool {
        self.0.discarded.load(Ordering::Acquire)
    }

    /// Whether the server is ready and waits to be claimed.
    pub fn is_ready(&self) -> bool {
        self.0.ready.load(Ordering::Acquire)
    }

    /// On the server: it is ready, and waits until it is claimed (`true`) or discarded
    /// (`false`).
    pub fn wait(&self) -> bool {
        self.0.ready.store(true, Ordering::Release);
        loop {
            if self.is_discarded() {
                return false;
            }
            if self.0.claimed.load(Ordering::Acquire) {
                return true;
            }
            std::thread::sleep(POLL);
        }
    }
}

/// Two parks are equal when they are the same.
impl PartialEq for ServerPark {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ServerPark {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parked_server_runs_once_claimed_and_stops_once_discarded() {
        let park = ServerPark::default();
        let server = park.clone();
        let waiting = std::thread::spawn(move || server.wait());
        while !park.is_ready() {
            std::thread::yield_now();
        }
        park.claim();
        assert!(waiting.join().unwrap());

        let park = ServerPark::default();
        park.discard();
        assert!(!park.wait());
        assert_ne!(park, ServerPark::default());
        assert_eq!(park, park.clone());
    }
}
