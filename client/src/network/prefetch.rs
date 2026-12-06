//! The join of the official server prepared behind the Multiplayer screen: while its card is
//! selected, for `PREPARE_AFTER` at least, with an account logged in and while the game may
//! prepare things in the background (`GraphicsSettings::preload`), what Join does before it
//! connects runs on a thread (`lobby_start_timed`): the hub is asked where the lobby is, which
//! starts a sleeping one, and its status port is waited for. The lobby and the hub's connect
//! token are kept, and asked again every `REFRESH_AFTER` while the card stays selected: a token
//! lives 60 s and opens one connection. Join then connects at once (`join_official_network`).

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use bevy::prelude::*;

use super::address::AddressResolver;
use super::hosted::{HostedStart, START_TIMEOUT};
use super::official::{lobby_start_timed, FetchedAt};
use super::status::StatusProbe;
use crate::account::file::AccountFile;

/// How long the card of the official server stays selected before its join is prepared.
pub const PREPARE_AFTER: Duration = Duration::from_secs(1);
/// How old a prepared join is when it is prepared again, while the card stays selected.
pub const REFRESH_AFTER: Duration = Duration::from_secs(45);
/// How old a prepared join may be to be used: the hub's token lives 60 s, and the connection
/// still has to be opened with it.
pub const FRESH_FOR: Duration = Duration::from_secs(50);
/// How long after a join that could not be prepared it is tried again.
pub const RETRY_AFTER: Duration = Duration::from_secs(30);

/// A join of the official server ready to connect: the lobby as `host:port` and resolved, the
/// hub's connect token for it, and when the hub gave them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedJoin {
    pub typed: String,
    pub resolved: SocketAddr,
    pub connect_token: Option<Vec<u8>>,
    pub fetched: Instant,
}

/// What a join of the official server finds prepared (`OfficialPrefetch::take_for`).
pub enum Prepared {
    /// A fresh join: connect at once.
    Ready(PreparedJoin),
    /// A join being prepared: its start, to wait for as Join's own.
    InFlight(HostedStart),
    /// Nothing: ask the hub.
    Nothing,
}

/// The join of the official server prepared in the background, for the account it was prepared
/// for. Dropping what it holds stops its thread (`HostedStart`).
#[derive(Resource, Default)]
pub struct OfficialPrefetch {
    /// The hub and the session of the account.
    account: Option<(String, String)>,
    in_flight: Option<(HostedStart, FetchedAt)>,
    ready: Option<PreparedJoin>,
    failed_at: Option<Instant>,
    /// Since when the join is wanted without a break.
    wanted_since: Option<Instant>,
}

impl OfficialPrefetch {
    fn is_for(&self, file: &AccountFile) -> bool {
        self.account
            .as_ref()
            .is_some_and(|(hub, session)| *hub == file.hub && *session == file.session)
    }

    /// Whether it holds anything, or prepares something.
    pub fn is_idle(&self) -> bool {
        self.account.is_none()
    }

    /// Drops what was prepared, and stops what is being prepared.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Keeps the join being prepared once it is, or when it failed.
    fn poll(&mut self, now: Instant) {
        let Some((start, fetched)) = &self.in_flight else {
            return;
        };
        let Some(result) = start.take_result() else {
            return;
        };
        match result {
            Ok((typed, resolved)) => {
                let fetched = fetched.lock().ok().and_then(|at| *at).unwrap_or(now);
                info!("The join of the official server is prepared: the lobby {typed}");
                self.ready = Some(PreparedJoin {
                    typed,
                    resolved,
                    connect_token: start.take_token(),
                    fetched,
                });
                self.failed_at = None;
            }
            Err(error) => {
                info!("The join of the official server could not be prepared: {error:?}");
                self.ready = None;
                self.failed_at = Some(now);
            }
        }
        self.in_flight = None;
    }

    /// Prepares the join of the official server with the account `wanted` once it has been
    /// wanted for `PREPARE_AFTER`, and again when what was prepared is `REFRESH_AFTER` old, or
    /// `RETRY_AFTER` after a failure. `None`: not wanted, nothing new is started, and what runs
    /// may finish.
    pub fn drive(
        &mut self,
        wanted: Option<&AccountFile>,
        seams: (StatusProbe, AddressResolver),
        now: Instant,
    ) {
        self.poll(now);
        let Some(file) = wanted else {
            self.wanted_since = None;
            return;
        };
        if !self.is_for(file) {
            self.clear();
            self.account = Some((file.hub.clone(), file.session.clone()));
        }
        let since = *self.wanted_since.get_or_insert(now);
        if now.duration_since(since) < PREPARE_AFTER || self.in_flight.is_some() {
            return;
        }
        if self
            .failed_at
            .is_some_and(|at| now.duration_since(at) < RETRY_AFTER)
        {
            return;
        }
        if self
            .ready
            .as_ref()
            .is_some_and(|ready| now.duration_since(ready.fetched) < REFRESH_AFTER)
        {
            return;
        }
        info!("Preparing the join of the official server");
        self.in_flight = Some(lobby_start_timed(file, seams, START_TIMEOUT));
    }

    /// What a join of the official server with the account `file` can use: a join prepared
    /// less than `FRESH_FOR` ago, else the one being prepared, else nothing. Either is taken:
    /// a connect token opens one connection.
    pub fn take_for(&mut self, file: &AccountFile, now: Instant) -> Prepared {
        if !self.is_for(file) {
            return Prepared::Nothing;
        }
        self.poll(now);
        if let Some(join) = self.ready.take() {
            let age = now.duration_since(join.fetched);
            if age < FRESH_FOR {
                // a refresh under way would only bring another token
                self.in_flight = None;
                return Prepared::Ready(join);
            }
            info!("The join of the official server prepared {age:?} ago is too old to use");
        }
        match self.in_flight.take() {
            Some((start, _)) => Prepared::InFlight(start),
            None => Prepared::Nothing,
        }
    }
}

#[cfg(test)]
impl OfficialPrefetch {
    /// The join prepared, if one is.
    pub(crate) fn ready(&self) -> Option<&PreparedJoin> {
        self.ready.as_ref()
    }

    /// Whether a join is being prepared.
    pub(crate) fn in_flight(&self) -> bool {
        self.in_flight.is_some()
    }

    /// A prefetch for `file` holding `join`, prepared already.
    pub(crate) fn holding(file: &AccountFile, join: PreparedJoin) -> Self {
        Self {
            account: Some((file.hub.clone(), file.session.clone())),
            ready: Some(join),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use uuid::Uuid;

    use super::*;
    use crate::account::test_hub::{Canned, TestHub};
    use crate::network::address::ServerAddress;
    use crate::network::status::ServerStatus;
    use rustcraft_protocol::api::AccountSummary;

    fn file(hub: &str) -> AccountFile {
        let summary = AccountSummary {
            id: Uuid::from_u128(1),
            username: "Steve".into(),
        };
        AccountFile::new(hub, &summary, "tok".into())
    }

    fn local(address: &ServerAddress) -> std::io::Result<SocketAddr> {
        Ok(SocketAddr::from(([127, 0, 0, 1], address.port)))
    }

    fn online(_: &str) -> ServerStatus {
        ServerStatus::Online {
            players: 0,
            max_players: 10,
            latency: Duration::from_millis(5),
        }
    }

    const SEAMS: (StatusProbe, AddressResolver) = (StatusProbe(online), AddressResolver(local));

    fn ready_hub() -> TestHub {
        TestHub::routes(vec![(
            "GET",
            "/v1/network".into(),
            vec![Canned::ok(
                r#"{"lobby":{"host":"play.example","port":25000,"connect_token":"AQID"},"games":[]}"#,
            )],
        )])
    }

    fn network_requests(hub: &TestHub) -> usize {
        hub.requests()
            .iter()
            .filter(|request| request.path == "/v1/network")
            .count()
    }

    /// Drives `prefetch` at `now` until its run is done.
    fn settle(prefetch: &mut OfficialPrefetch, wanted: Option<&AccountFile>, now: Instant) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while prefetch.in_flight() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
            prefetch.poll(now);
        }
        prefetch.drive(wanted, SEAMS, now);
    }

    #[test]
    fn the_join_is_prepared_once_wanted_for_a_second_then_refreshed() {
        let hub = ready_hub();
        let account = file(&hub.url);
        let mut prefetch = OfficialPrefetch::default();
        let t0 = Instant::now();
        prefetch.drive(Some(&account), SEAMS, t0);
        prefetch.drive(Some(&account), SEAMS, t0 + Duration::from_millis(900));
        assert!(!prefetch.in_flight());
        prefetch.drive(Some(&account), SEAMS, t0 + PREPARE_AFTER);
        assert!(prefetch.in_flight());
        settle(&mut prefetch, Some(&account), t0 + PREPARE_AFTER);
        let ready = prefetch.ready().expect("prepared").clone();
        assert_eq!(ready.typed, "play.example:25000");
        assert_eq!(ready.resolved, "127.0.0.1:25000".parse().unwrap());
        assert_eq!(ready.connect_token, Some(vec![1, 2, 3]));
        assert_eq!(network_requests(&hub), 1);

        // still fresh: not asked again
        prefetch.drive(Some(&account), SEAMS, ready.fetched + REFRESH_AFTER / 2);
        assert!(!prefetch.in_flight());
        // old: asked again, the old one kept meanwhile
        prefetch.drive(Some(&account), SEAMS, ready.fetched + REFRESH_AFTER);
        assert!(prefetch.in_flight());
        assert!(prefetch.ready().is_some());
        settle(&mut prefetch, Some(&account), ready.fetched + REFRESH_AFTER);
        assert_eq!(network_requests(&hub), 2);
    }

    #[test]
    fn nothing_is_prepared_while_unwanted_and_the_wait_starts_again() {
        let hub = ready_hub();
        let account = file(&hub.url);
        let mut prefetch = OfficialPrefetch::default();
        let t0 = Instant::now();
        for step in 0..30 {
            prefetch.drive(None, SEAMS, t0 + Duration::from_secs(step));
        }
        prefetch.drive(Some(&account), SEAMS, t0);
        // the card left and selected again: a full second again
        prefetch.drive(None, SEAMS, t0 + Duration::from_millis(600));
        prefetch.drive(Some(&account), SEAMS, t0 + Duration::from_millis(1200));
        assert!(!prefetch.in_flight());
        assert_eq!(network_requests(&hub), 0);
    }

    #[test]
    fn a_fresh_join_is_used_once_and_a_stale_one_never() {
        let account = file("http://127.0.0.1:1");
        let now = Instant::now();
        let join = |age: Duration| PreparedJoin {
            typed: "play.example:25000".into(),
            resolved: "127.0.0.1:25000".parse().unwrap(),
            connect_token: Some(vec![1]),
            fetched: now - age,
        };
        let mut prefetch = OfficialPrefetch::holding(&account, join(Duration::from_secs(10)));
        assert!(
            matches!(prefetch.take_for(&account, now), Prepared::Ready(j) if j == join(Duration::from_secs(10)))
        );
        // the token opens one connection
        assert!(matches!(
            prefetch.take_for(&account, now),
            Prepared::Nothing
        ));

        let mut stale = OfficialPrefetch::holding(&account, join(FRESH_FOR));
        assert!(matches!(stale.take_for(&account, now), Prepared::Nothing));

        // another account's is not used
        let mut other = OfficialPrefetch::holding(&account, join(Duration::ZERO));
        let mut someone = file("http://127.0.0.1:1");
        someone.session = "other".into();
        assert!(matches!(other.take_for(&someone, now), Prepared::Nothing));
    }

    /// How many times `slow` was asked.
    static ASKED: AtomicUsize = AtomicUsize::new(0);

    /// Offline for its first 4 asks, then online: a lobby that starts.
    fn slow(_: &str) -> ServerStatus {
        if ASKED.fetch_add(1, Ordering::SeqCst) < 4 {
            ServerStatus::Offline
        } else {
            online("")
        }
    }

    #[test]
    fn a_join_being_prepared_is_adopted_with_its_token() {
        let hub = ready_hub();
        let account = file(&hub.url);
        let mut prefetch = OfficialPrefetch::default();
        let t0 = Instant::now();
        let seams = (StatusProbe(slow), AddressResolver(local));
        prefetch.drive(Some(&account), seams, t0);
        prefetch.drive(Some(&account), seams, t0 + PREPARE_AFTER);
        assert!(prefetch.in_flight());
        let Prepared::InFlight(start) = prefetch.take_for(&account, t0 + PREPARE_AFTER) else {
            panic!("the join being prepared is not adopted");
        };
        assert!(!prefetch.in_flight());
        let deadline = Instant::now() + Duration::from_secs(10);
        let result = loop {
            if let Some(result) = start.take_result() {
                break result;
            }
            assert!(Instant::now() < deadline, "the start never ended");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(
            result,
            Ok((
                "play.example:25000".into(),
                "127.0.0.1:25000".parse().unwrap()
            ))
        );
        assert_eq!(start.take_token(), Some(vec![1, 2, 3]));
        assert_eq!(network_requests(&hub), 1);
    }

    #[test]
    fn a_failure_is_tried_again_later_only() {
        let hub = TestHub::routes(vec![(
            "GET",
            "/v1/network".into(),
            vec![Canned::error(503, "no_free_slot", "Full.")],
        )]);
        let account = file(&hub.url);
        let mut prefetch = OfficialPrefetch::default();
        let t0 = Instant::now();
        prefetch.drive(Some(&account), SEAMS, t0);
        prefetch.drive(Some(&account), SEAMS, t0 + PREPARE_AFTER);
        settle(&mut prefetch, Some(&account), t0 + PREPARE_AFTER);
        assert!(prefetch.ready().is_none());
        assert!(!prefetch.in_flight());
        prefetch.drive(Some(&account), SEAMS, t0 + PREPARE_AFTER + RETRY_AFTER / 2);
        assert!(!prefetch.in_flight());
        prefetch.drive(Some(&account), SEAMS, t0 + PREPARE_AFTER + RETRY_AFTER);
        assert!(prefetch.in_flight());
    }
}
