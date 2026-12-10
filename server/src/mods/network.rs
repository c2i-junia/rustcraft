//! The interface `network` of the mods (`crates/modapi/wit/modapi.wit`), on a server of the
//! official network: a lobby or a game instance (`--realm` of a public kind). The tick never
//! waits for the hub. A call of a mod checks what it can at once and hands the request to a
//! thread: one thread per place (`queue`, `to-lobby`), profile or catalogue asked, and a single
//! worker, in order, for the phases and the results. The answers come back through a channel,
//! taken once per tick (`network_system`): a place found is a transfer the host pushes itself
//! (`PendingTransfers`, with the hub's connect token), a ghost loaded is held by the server
//! (`crate::ghosts`), then the mods that registered `on-network` are told (`queue-result`,
//! `profile-result`, `games-result`, `report-result`, `ghost-saved`, `ghost-loaded`). The ghosts
//! saved and loaded have a thread each, as the profiles.
//!
//! The habitants (`docs/reference/architecture/habitants.md`) have a thread of their own, started
//! by the first call of `habitants-policy` or `report-habitants`: it tells the hub the personas
//! the server runs, at once and every [`HABITANTS_EVERY`] after, and keeps the policy the hub
//! answers, which `habitants-policy` reads without waiting.
//!
//! An instance still starting (202) is asked again by the thread of the request, every
//! `NetworkHandle::retry_every`, at most `PLACE_TRIES` times and for `PLACE_GIVE_UP`, while its
//! player is connected.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bevy::log::{info, warn};
use rustcraft_protocol::api::{
    ghost_data, Credit, GameResult, GhostRun, GhostSaved, GhostUpload, HabitantsPolicy,
    NetworkGameInfo, NetworkPhase, NetworkProfile, PhaseRequest, RealmConfig, RealmKind,
    ResultsRequest, SeasonWeek,
};
use shared::messages::PlayerId;
use uuid::Uuid;

use crate::hub::{
    load_ghost, network_games, network_profile, report_habitants, request_place, save_ghost,
    send_phase, send_results, PlaceAnswer, RealmLink, ResultsAnswer,
};

/// How many times a place is asked while its instance starts (202), and how long between two
/// asks by default, for `PLACE_GIVE_UP` at most, as long as the hub's connect token lasts. A
/// hub of this version waits for the instance before it answers (up to 5 s), so the asks rarely
/// wait: an instance that answered just after one waited up to 2 s more before.
pub const PLACE_TRIES: u32 = 120;
pub const PLACE_RETRY_EVERY: Duration = Duration::from_millis(500);
/// How long a place is asked for in all while its instance starts.
pub const PLACE_GIVE_UP: Duration = Duration::from_secs(60);
/// How many times a phase, and the results, are sent while the hub cannot be reached.
const PHASE_TRIES: u32 = 3;
const RESULTS_TRIES: u32 = 5;
/// How often the habitants a server runs are told to the hub, which forgets them after 90 s.
pub const HABITANTS_EVERY: Duration = Duration::from_secs(30);
/// The most habitants a report names: more than the population (`crates/habitants`).
const MOST_HABITANTS: usize = 512;
/// The most requests of the mods waiting for the hub at once (places, profiles, catalogues):
/// past it, a call is refused.
pub const REQUESTS_IN_FLIGHT: usize = 64;

/// What a server is on the official network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkInstance {
    Lobby,
    /// An instance of the game of this id.
    Game(String),
}

impl NetworkInstance {
    /// What the realm of `config` is on the network; none for a hosted world.
    pub fn of(config: &RealmConfig) -> Option<Self> {
        match (config.kind, &config.game) {
            (RealmKind::Lobby, _) => Some(Self::Lobby),
            (RealmKind::Game, Some(game)) => Some(Self::Game(game.clone())),
            _ => None,
        }
    }
}

/// The answer to a request of a mod, for the pack `pack`.
pub(crate) struct Answer {
    pub(crate) pack: String,
    pub(crate) kind: AnswerKind,
}

// a few answers a second at most, the profile's with its season: not worth a box
#[allow(clippy::large_enum_variant)]
pub(crate) enum AnswerKind {
    /// How a `queue` (`game`) or a `to-lobby` (none) went: `Starting` the first time an
    /// instance starts, and the last answer once more. `ticket` names the request.
    Place {
        player: PlayerId,
        ticket: u64,
        answer: PlaceAnswer,
    },
    Profile {
        player: PlayerId,
        profile: Result<NetworkProfile, String>,
    },
    Games(Result<Vec<NetworkGameInfo>, String>),
    Report(Result<Vec<Credit>, String>),
    /// How the hub took the ghost of a run of `account` on `course`.
    GhostSaved {
        course: String,
        account: Uuid,
        saved: Result<GhostSaved, String>,
    },
    /// The run asked for under the number `request`, none when the hub has none.
    GhostLoaded {
        request: u64,
        run: Result<Option<GhostRun>, String>,
    },
}

/// What the ordered worker sends.
enum Job {
    Phase(PhaseRequest),
    Results {
        pack: String,
        request: ResultsRequest,
    },
}

#[derive(Default)]
struct Requests {
    /// The players asked a place for, with the ticket of the request, until its answer is
    /// handed to the mods or they leave.
    places: HashMap<PlayerId, u64>,
    next_ticket: u64,
    /// The requests whose thread runs.
    in_flight: usize,
    /// Whether the results of this round were sent.
    reported: bool,
    /// The rounds this start reported before this one: the instance plays again once it told
    /// the hub it waits, or plays, after a report.
    round: u32,
    /// The number of the last ghost asked for (`load_ghost`).
    last_ghost_request: u64,
}

/// The policy of no habitant: the admins turned them off, or a server of the tests that did not
/// ask for them ([`NetworkHandle::set_habitants_default`]).
fn no_habitants() -> HabitantsPolicy {
    HabitantsPolicy {
        enabled: false,
        ..HabitantsPolicy::default()
    }
}

/// The habitants of the server, as its mods told them, and the hub's policy for them.
struct Habitants {
    /// The personas the server runs, as last reported by a mod.
    running: Vec<u32>,
    /// The hub's last answer; until it answers, and while it cannot be reached before, the
    /// default ([`NetworkHandle::set_habitants_default`]): off unless the server allows them.
    policy: HabitantsPolicy,
    /// Whether the hub answered once.
    answered: bool,
    /// Wakes the thread of the habitants, once it runs, to report at once.
    wake: Option<Sender<()>>,
}

struct Inner {
    link: RealmLink,
    instance: NetworkInstance,
    answer: Sender<Answer>,
    answers: Mutex<Receiver<Answer>>,
    jobs: Mutex<Sender<Job>>,
    requests: Mutex<Requests>,
    retry_every: Duration,
    /// The week of the season running, as the hub last told it in the realm's config.
    season: Mutex<Option<SeasonWeek>>,
    /// Whether the hub is the bench's (`crate::bench`).
    bench: std::sync::atomic::AtomicBool,
    habitants: Mutex<Habitants>,
}

/// The link of the mods to the hub of their server, shared by every instance of every pack, so
/// that a reload keeps the requests running and the results sent.
#[derive(Clone)]
pub struct NetworkHandle(Arc<Inner>);

/// Ends a request: one fewer in flight once its thread is done.
struct InFlight(Arc<Inner>);

impl Drop for InFlight {
    fn drop(&mut self) {
        let mut requests = self.0.requests();
        requests.in_flight = requests.in_flight.saturating_sub(1);
    }
}

impl Inner {
    fn requests(&self) -> std::sync::MutexGuard<'_, Requests> {
        self.requests.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, pack: &str, kind: AnswerKind) {
        let _ = self.answer.send(Answer {
            pack: pack.to_string(),
            kind,
        });
    }

    /// Whether the request `ticket` for `player` still waits.
    fn waits(&self, player: PlayerId, ticket: u64) -> bool {
        self.requests().places.get(&player) == Some(&ticket)
    }
}

impl NetworkHandle {
    /// The link of a server of the network, `instance`, to its hub through `link`; an instance
    /// still starting is asked again every `retry_every`.
    pub fn new(link: RealmLink, instance: NetworkInstance, retry_every: Duration) -> Self {
        let (answer, answers) = channel();
        let (jobs, work) = channel();
        let inner = Arc::new(Inner {
            link,
            instance,
            answer,
            answers: Mutex::new(answers),
            jobs: Mutex::new(jobs),
            requests: Mutex::new(Requests::default()),
            retry_every,
            season: Mutex::new(None),
            bench: std::sync::atomic::AtomicBool::new(false),
            habitants: Mutex::new(Habitants {
                running: Vec::new(),
                policy: no_habitants(),
                answered: false,
                wake: None,
            }),
        });
        let worker = Arc::downgrade(&inner);
        std::thread::Builder::new()
            .name("mods network".to_string())
            .spawn(move || run_jobs(&worker, &work))
            .expect("a thread for the network of the mods");
        Self(inner)
    }

    pub fn instance(&self) -> &NetworkInstance {
        &self.0.instance
    }

    /// Whether the hub of this server is the bench's (`crate::bench`).
    pub fn bench(&self) -> bool {
        self.0.bench.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Says whether the hub of this server is the bench's.
    pub fn set_bench(&self, bench: bool) {
        (self.0.bench).store(bench, std::sync::atomic::Ordering::Relaxed);
    }

    /// The week of the season running, as the hub last told it (`RealmConfig::season`).
    pub fn season(&self) -> Option<SeasonWeek> {
        self.0
            .season
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Keeps the week of the season of the last config the hub sent.
    pub fn set_season(&self, season: Option<SeasonWeek>) {
        *self.0.season.lock().unwrap_or_else(PoisonError::into_inner) = season;
    }

    fn habitants(&self) -> std::sync::MutexGuard<'_, Habitants> {
        self.0
            .habitants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts the thread of the habitants, unless it runs: it reports at once.
    fn watch_habitants(&self, habitants: &mut Habitants) {
        if habitants.wake.is_some() {
            return;
        }
        let (wake, woken) = channel();
        habitants.wake = Some(wake);
        let inner = Arc::downgrade(&self.0);
        std::thread::Builder::new()
            .name("mods habitants".to_string())
            .spawn(move || run_habitants(&inner, &woken))
            .expect("a thread for the habitants of the mods");
    }

    /// Sets the policy for the habitants until the hub answers, and while it cannot be reached
    /// before: on (`HabitantsPolicy::default`) when `on`, as the `server` binary does
    /// (`ServerOptions::habitants`), else off, as a new handle has it, so that the servers of
    /// the tests run no habitant unless they ask for them, or their hub's answer does.
    pub fn set_habitants_default(&self, on: bool) {
        let mut habitants = self.habitants();
        if !habitants.answered {
            habitants.policy = if on {
                HabitantsPolicy::default()
            } else {
                no_habitants()
            };
        }
    }

    /// The hub's policy for the habitants of this server: the last it answered, the default
    /// (`set_habitants_default`) until then.
    pub(crate) fn habitants_policy(&self) -> HabitantsPolicy {
        let mut habitants = self.habitants();
        self.watch_habitants(&mut habitants);
        habitants.policy.clone()
    }

    /// Keeps `personas` as the habitants this server runs, and tells the hub at once when they
    /// changed.
    pub(crate) fn report_habitants(&self, mut personas: Vec<u32>) {
        personas.sort_unstable();
        personas.dedup();
        personas.truncate(MOST_HABITANTS);
        let mut habitants = self.habitants();
        let changed = habitants.running != personas;
        habitants.running = personas;
        if habitants.wake.is_none() {
            self.watch_habitants(&mut habitants);
        } else if changed {
            if let Some(wake) = &habitants.wake {
                let _ = wake.send(());
            }
        }
    }

    /// Starts a request of the pack `pack`: an error when too many wait already.
    fn start(&self) -> Result<InFlight, String> {
        let mut requests = self.0.requests();
        if requests.in_flight >= REQUESTS_IN_FLIGHT {
            return Err("too many requests wait for the hub".to_string());
        }
        requests.in_flight += 1;
        Ok(InFlight(self.0.clone()))
    }

    /// Asks a place for `player`, of `account`, in an instance of `game`, or in a lobby.
    pub(crate) fn place(
        &self,
        pack: &str,
        player: PlayerId,
        account: Uuid,
        game: Option<String>,
    ) -> Result<(), String> {
        let ticket = {
            let mut requests = self.0.requests();
            if requests.places.contains_key(&player) {
                return Err("a place was already asked for this player".to_string());
            }
            requests.next_ticket += 1;
            requests.next_ticket
        };
        let guard = self.start()?;
        self.0.requests().places.insert(player, ticket);
        let (inner, pack) = (self.0.clone(), pack.to_string());
        std::thread::spawn(move || {
            let _guard = guard;
            let mut told_starting = false;
            let asked = std::time::Instant::now();
            for _ in 0..PLACE_TRIES {
                if !inner.waits(player, ticket) {
                    return;
                }
                if asked.elapsed() >= PLACE_GIVE_UP {
                    break;
                }
                let answer = request_place(&inner.link, account, game.as_deref());
                if answer != PlaceAnswer::Starting {
                    inner.send(
                        &pack,
                        AnswerKind::Place {
                            player,
                            ticket,
                            answer,
                        },
                    );
                    return;
                }
                if !told_starting {
                    told_starting = true;
                    inner.send(
                        &pack,
                        AnswerKind::Place {
                            player,
                            ticket,
                            answer: PlaceAnswer::Starting,
                        },
                    );
                }
                std::thread::sleep(inner.retry_every);
            }
            inner.send(
                &pack,
                AnswerKind::Place {
                    player,
                    ticket,
                    answer: PlaceAnswer::Failed("no instance was ready in time".to_string()),
                },
            );
        });
        Ok(())
    }

    /// Asks the profile of `player`, of `account`.
    pub(crate) fn profile(
        &self,
        pack: &str,
        player: PlayerId,
        account: Uuid,
    ) -> Result<(), String> {
        let guard = self.start()?;
        let (inner, pack) = (self.0.clone(), pack.to_string());
        std::thread::spawn(move || {
            let _guard = guard;
            let profile = network_profile(&inner.link, account);
            inner.send(&pack, AnswerKind::Profile { player, profile });
        });
        Ok(())
    }

    /// Asks the catalogue of the games.
    pub(crate) fn games(&self, pack: &str) -> Result<(), String> {
        let guard = self.start()?;
        let (inner, pack) = (self.0.clone(), pack.to_string());
        std::thread::spawn(move || {
            let _guard = guard;
            inner.send(&pack, AnswerKind::Games(network_games(&inner.link)));
        });
        Ok(())
    }

    /// The game of this instance, which the ghosts are kept for; an error elsewhere.
    fn game(&self) -> Result<(), String> {
        match self.0.instance {
            NetworkInstance::Game(_) => Ok(()),
            NetworkInstance::Lobby => Err("only a game instance has ghosts".to_string()),
        }
    }

    /// Keeps `bytes`, a ghost, on the hub as a run of `account` of `time_ms` on `course`.
    pub(crate) fn save_ghost(
        &self,
        pack: &str,
        course: String,
        account: Uuid,
        time_ms: u64,
        bytes: &[u8],
    ) -> Result<(), String> {
        self.game()?;
        let guard = self.start()?;
        let upload = GhostUpload {
            time_ms,
            data: ghost_data(bytes),
        };
        let (inner, pack) = (self.0.clone(), pack.to_string());
        std::thread::spawn(move || {
            let _guard = guard;
            let saved = save_ghost(&inner.link, &course, account, &upload);
            inner.send(
                &pack,
                AnswerKind::GhostSaved {
                    course,
                    account,
                    saved,
                },
            );
        });
        Ok(())
    }

    /// Asks the best run of `account` on `course`, or its record for none: the number of the
    /// request, which its answer comes with.
    pub(crate) fn load_ghost(
        &self,
        pack: &str,
        course: String,
        account: Option<Uuid>,
    ) -> Result<u64, String> {
        self.game()?;
        let guard = self.start()?;
        let request = {
            let mut requests = self.0.requests();
            requests.last_ghost_request += 1;
            requests.last_ghost_request
        };
        let (inner, pack) = (self.0.clone(), pack.to_string());
        std::thread::spawn(move || {
            let _guard = guard;
            let run = load_ghost(&inner.link, &course, account);
            inner.send(&pack, AnswerKind::GhostLoaded { request, run });
        });
        Ok(request)
    }

    fn job(&self, job: Job) -> Result<(), String> {
        self.0
            .jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(job)
            .map_err(|_| "the hub cannot be reached".to_string())
    }

    /// Tells the hub the phase of this game instance, with `players` connected and the most
    /// `max_players` its round takes, when its game says. Waiting after a report begins the next
    /// round, whose results may be sent in turn; so does Playing, the next game of a series,
    /// which begins without waiting.
    pub(crate) fn set_phase(
        &self,
        phase: NetworkPhase,
        players: u32,
        max_players: Option<u32>,
    ) -> Result<(), String> {
        if !matches!(self.0.instance, NetworkInstance::Game(_)) {
            return Err("only a game instance has a phase".to_string());
        }
        if phase != NetworkPhase::Ending {
            let mut requests = self.0.requests();
            if requests.reported {
                requests.reported = false;
                requests.round += 1;
            }
        }
        self.job(Job::Phase(PhaseRequest {
            phase,
            players,
            max_players,
        }))
    }

    /// Sends the results of the round, once per round.
    pub(crate) fn report(&self, pack: &str, results: Vec<GameResult>) -> Result<(), String> {
        if !matches!(self.0.instance, NetworkInstance::Game(_)) {
            return Err("only a game instance has results".to_string());
        }
        let round = {
            let mut requests = self.0.requests();
            if requests.reported {
                return Err("the results of this round were already reported".to_string());
            }
            requests.reported = true;
            requests.round
        };
        self.job(Job::Results {
            pack: pack.to_string(),
            request: ResultsRequest { results, round },
        })
    }

    /// The answers come since the last call, in order.
    pub(crate) fn take_answers(&self) -> Vec<Answer> {
        self.0
            .answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .try_iter()
            .collect()
    }

    /// Whether the answer of the place `ticket` of `player` is the one awaited, the last of its
    /// request when `last`, after which a place may be asked for it again.
    pub(crate) fn awaited(&self, player: PlayerId, ticket: u64, last: bool) -> bool {
        let mut requests = self.0.requests();
        if requests.places.get(&player) != Some(&ticket) {
            return false;
        }
        if last {
            requests.places.remove(&player);
        }
        true
    }

    /// Forgets the places asked for the players that `connected` does not keep: their threads
    /// stop asking.
    pub(crate) fn forget_gone(&self, connected: impl Fn(PlayerId) -> bool) {
        let mut requests = self.0.requests();
        if !requests.places.is_empty() {
            requests.places.retain(|player, _| connected(*player));
        }
    }
}

/// Sends the phases and the results, in the order they were asked, until the handle is gone.
/// Reports the habitants of the server to the hub, at once, then when woken and every
/// [`HABITANTS_EVERY`], keeping the policy it answers, until the handle is gone.
fn run_habitants(inner: &std::sync::Weak<Inner>, woken: &Receiver<()>) {
    loop {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let running = inner
            .habitants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .running
            .clone();
        match report_habitants(&inner.link, running) {
            Ok(policy) => {
                let mut habitants = inner
                    .habitants
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                habitants.policy = policy;
                habitants.answered = true;
            }
            Err(err) => {
                warn!("Could not tell the hub the habitants, keeping its last policy: {err}")
            }
        }
        drop(inner);
        match woken.recv_timeout(HABITANTS_EVERY) {
            Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // the wakes of a burst make one report
                while woken.try_recv().is_ok() {}
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn run_jobs(inner: &std::sync::Weak<Inner>, work: &Receiver<Job>) {
    while let Ok(job) = work.recv() {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        match job {
            Job::Phase(request) => {
                let phase = request.phase;
                for tries in 1..=PHASE_TRIES {
                    match send_phase(&inner.link, &request) {
                        Ok(()) => break,
                        Err(err) if tries == PHASE_TRIES => {
                            warn!("Could not tell the hub the phase {}: {err}", phase.name());
                        }
                        Err(_) => std::thread::sleep(inner.retry_every),
                    }
                }
            }
            Job::Results { pack, request } => {
                let mut outcome = Err("the hub cannot be reached".to_string());
                for tries in 1..=RESULTS_TRIES {
                    match send_results(&inner.link, &request) {
                        ResultsAnswer::Credited(credited) => {
                            info!("The hub took the results of the round");
                            outcome = Ok(credited);
                            break;
                        }
                        ResultsAnswer::Refused(err) => {
                            warn!("The hub refused the results of the round: {err}");
                            outcome = Err(err);
                            break;
                        }
                        ResultsAnswer::Retry(err) => {
                            if tries == RESULTS_TRIES {
                                warn!("Could not send the results of the round to the hub: {err}");
                                outcome = Err(err);
                            } else {
                                std::thread::sleep(inner.retry_every);
                            }
                        }
                    }
                }
                inner.send(&pack, AnswerKind::Report(outcome));
            }
        }
    }
}
