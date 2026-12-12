//! The state of the relay, in memory: its sessions, their tokens and where their peers are.
//! Everything here is pure: the UDP task (`server.rs`) and the routes (`routes.rs`) hand it the
//! datagrams, the time and the random source, and send what it answers.

use std::{
    collections::HashMap,
    net::SocketAddr,
    time::{Duration, Instant},
};

use rand::{rngs::StdRng, Rng, RngCore, SeedableRng};
use rustcraft_protocol::relay::{
    decode_candidates, Candidates, Packet, PacketKind, PeerInfo, RelayToken, CODE_ALPHABET,
    CODE_LENGTH, IDLE_TIMEOUT_SECS, TOKEN_BYTES,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The guests a session takes at once, tokens handed out but not used yet counted.
pub const MAX_GUESTS: usize = 4;
/// The sessions the hub relays at once, unless `--relay-max-sessions` says otherwise.
pub const MAX_SESSIONS: usize = 50;
/// The bytes a session forwards per second, both ways and all its guests together, sustained:
/// far over what a game of five needs (renet sends a few tens of KiB/s per player, more while
/// chunks load), far under what would let a session crowd the hub's uplink.
pub const RATE_BYTES_PER_SEC: f64 = 1024.0 * 1024.0;
/// The bytes a session may forward at once over [`RATE_BYTES_PER_SEC`], such as the chunks
/// sent to a guest that just joined. Packets beyond it are dropped, which netcode resends.
pub const BURST_BYTES: f64 = 512.0 * 1024.0;
/// How long a session lives without a `Hello` of its host, and a guest that sent nothing. A
/// guest token never used is forgotten as long after it was handed out.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(IDLE_TIMEOUT_SECS);
/// The window the recent rate of a session is measured over.
pub const RATE_WINDOW: Duration = Duration::from_secs(10);
/// The closed sessions kept until [`Sessions::take_closed`] writes them down: past it, the
/// history loses the newest ones rather than the hub its memory.
pub const MAX_CLOSED_KEPT: usize = 10_000;

/// The times the relay pairs a guest with its host for a punch (`relay::punch`): enough for a
/// `Peer` lost on the way, few enough that a bridge cannot make the relay talk at will.
pub const MAX_PAIRINGS: u8 = 3;
/// The least time between two pairings of a guest.
pub const PAIRING_EVERY: Duration = Duration::from_secs(1);

/// A packet the relay sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outgoing {
    /// The datagram just received, as it is, to `to`.
    Forward { to: SocketAddr },
    /// A `Hello` or a `Close` of `token`, to `to`.
    Control {
        to: SocketAddr,
        token: RelayToken,
        kind: PacketKind,
    },
    /// A `Peer` of the pair of the guest `token`, to one side of it: where the other side may
    /// be reached.
    Peer {
        to: SocketAddr,
        token: RelayToken,
        peer: PeerInfo,
    },
}

/// Why a session cannot be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooManySessions;

/// Why a code, or a host, lets no one in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinError {
    UnknownCode,
    /// The host named has no session open ([`Sessions::join_host`]).
    NotHosting,
    SessionFull,
}

/// The bounds of the limits an admin sets ([`Limits::check`]).
pub const MAX_SESSIONS_BOUNDS: (usize, usize) = (1, 500);
/// The host's bridge serves 4 guests at most (`relay::bridge::MAX_GUESTS`).
pub const MAX_GUESTS_BOUNDS: (usize, usize) = (1, MAX_GUESTS);
/// KiB/s: from what a game of two barely needs to what one machine's uplink spares.
pub const RATE_KIB_BOUNDS: (u32, u32) = (128, 8 * 1024);
/// Seconds: three `Hello`s of the host (every 10 s) at least, 10 minutes at most.
pub const IDLE_SECS_BOUNDS: (u64, u64) = (30, 600);

/// What the relay allows, which an admin changes while it runs (`crate::hosting::limits`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// No new session opens; those open go on, and their friends still join.
    pub paused: bool,
    /// The sessions at once.
    pub max_sessions: usize,
    /// The guests of a session, tokens handed out and not used yet counted.
    pub max_guests: usize,
    /// The bytes a session forwards per second, in KiB, both ways together; its burst is half.
    pub rate_kib: u32,
    /// How long a session lives without a `Hello` of its host, and a guest that sent nothing.
    pub idle_secs: u64,
}

impl Limits {
    /// The limits of a hub that holds `max_sessions` (`--relay-max-sessions`), nothing changed.
    pub fn defaults(max_sessions: usize) -> Self {
        Self {
            paused: false,
            max_sessions,
            max_guests: MAX_GUESTS,
            rate_kib: (RATE_BYTES_PER_SEC / 1024.0) as u32,
            idle_secs: IDLE_TIMEOUT.as_secs(),
        }
    }

    pub fn rate(&self) -> f64 {
        f64::from(self.rate_kib) * 1024.0
    }

    pub fn burst(&self) -> f64 {
        self.rate() / 2.0
    }

    pub fn idle(&self) -> Duration {
        Duration::from_secs(self.idle_secs)
    }

    /// Why these limits are refused, in English, or nothing.
    pub fn check(&self) -> Result<(), String> {
        let (min, max) = MAX_SESSIONS_BOUNDS;
        if !(min..=max).contains(&self.max_sessions) {
            return Err(format!("Invites at once are {min} to {max}."));
        }
        let (min, max) = MAX_GUESTS_BOUNDS;
        if !(min..=max).contains(&self.max_guests) {
            return Err(format!("Friends per world are {min} to {max}."));
        }
        let (min, max) = RATE_KIB_BOUNDS;
        if !(min..=max).contains(&self.rate_kib) {
            return Err(format!("The rate of an invite is {min} to {max} KiB/s."));
        }
        let (min, max) = IDLE_SECS_BOUNDS;
        if !(min..=max).contains(&self.idle_secs) {
            return Err(format!(
                "An invite ends without its host after {min} to {max} seconds."
            ));
        }
        Ok(())
    }
}

/// A byte budget refilled at its rate up to its burst: [`RATE_BYTES_PER_SEC`] and
/// [`BURST_BYTES`] unless the limits say otherwise.
#[derive(Clone, Copy, Debug)]
pub struct TokenBucket {
    bytes: f64,
    at: Instant,
    rate: f64,
    burst: f64,
}

impl TokenBucket {
    pub fn full(now: Instant) -> Self {
        Self::with_rate(now, RATE_BYTES_PER_SEC, BURST_BYTES)
    }

    pub fn with_rate(now: Instant, rate: f64, burst: f64) -> Self {
        Self {
            bytes: burst,
            at: now,
            rate,
            burst,
        }
    }

    /// Takes a new rate and burst from now on, what it holds kept within the burst.
    pub fn set_rate(&mut self, rate: f64, burst: f64) {
        self.rate = rate;
        self.burst = burst;
        self.bytes = self.bytes.min(burst);
    }

    /// Spends `len` bytes at `now`, or nothing when the budget has not that much left.
    pub fn take(&mut self, len: usize, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.at).as_secs_f64();
        self.bytes = (self.bytes + elapsed * self.rate).min(self.burst);
        self.at = self.at.max(now);
        let len = len as f64;
        if self.bytes < len {
            return false;
        }
        self.bytes -= len;
        true
    }
}

/// The datagrams forwarded one way, and their bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Flow {
    pub bytes: u64,
    pub packets: u64,
}

impl Flow {
    fn add(&mut self, len: usize) {
        self.bytes += len as u64;
        self.packets += 1;
    }
}

/// The bytes of the window under way, and the rate of the last one that ended.
#[derive(Clone, Copy, Debug)]
struct RateWindow {
    start: Instant,
    bytes: u64,
    last: f64,
}

impl RateWindow {
    fn new(now: Instant) -> Self {
        Self {
            start: now,
            bytes: 0,
            last: 0.0,
        }
    }

    fn add(&mut self, len: usize, now: Instant) {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= RATE_WINDOW {
            self.last = self.bytes as f64 / elapsed.as_secs_f64();
            self.start = now;
            self.bytes = 0;
        }
        self.bytes += len as u64;
    }

    /// Bytes per second over the last window of [`RATE_WINDOW`] or more that ended at `now`:
    /// the window under way once it is that long (so a session gone quiet falls to 0), the last
    /// one before.
    fn rate(&self, now: Instant) -> f64 {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= RATE_WINDOW {
            self.bytes as f64 / elapsed.as_secs_f64()
        } else {
            self.last
        }
    }
}

/// Why the relay said no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A code that names no session, or is not a code.
    UnknownCode,
    /// An address refused by the limiter of wrong codes (429).
    RateLimited,
    /// A session that has its [`MAX_GUESTS`].
    SessionFull,
    /// A new session over the relay's most.
    RelayFull,
    /// A new session while an admin paused the new invites.
    Paused,
}

/// The refusals since the hub started, by cause.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Refusals {
    pub unknown_code: u64,
    pub rate_limited: u64,
    pub session_full: u64,
    pub relay_full: u64,
    pub paused: u64,
}

/// What the relay did since the hub started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Totals {
    /// The datagrams forwarded, both ways, every session together.
    pub relayed: Flow,
    pub sessions_opened: u64,
    pub refused: Refusals,
}

/// A session that ended, for the history: no account, no code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClosedSession {
    pub opened: Instant,
    pub closed: Instant,
    /// The guests that came: those that sent a packet, each once.
    pub friends: u32,
    /// The bytes it forwarded, both ways.
    pub bytes: u64,
}

/// A guest of a session, as the web admin reads it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct GuestSnapshot {
    pub account: Uuid,
    /// Seconds since its token was handed out.
    pub joined_secs: u64,
    /// Seconds since its first packet; none while it sent nothing.
    pub arrived_secs: Option<u64>,
}

/// A session as the friends' lists read it ([`Sessions::friends_of`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendSession {
    /// The account that opened it.
    pub host: Uuid,
    /// Its guests, with whether each came (sent a packet), tokens not used yet counted.
    pub guests: Vec<(Uuid, bool)>,
    /// Whether it takes one more guest.
    pub room: bool,
    /// The most guests it takes.
    pub max: usize,
}

/// A session, as the web admin reads it: never its code nor its tokens.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SessionSnapshot {
    /// The account that opened it.
    pub host: Uuid,
    pub open_secs: u64,
    /// Seconds since the host's last `Hello`; none before its first.
    pub heard_secs: Option<u64>,
    /// Its guests, those arrived first, by arrival.
    pub guests: Vec<GuestSnapshot>,
    /// From its guests to its host, and from its host to its guests.
    pub to_host: Flow,
    pub to_guests: Flow,
    /// Packets dropped over its rate.
    pub throttled: u64,
    /// Bytes per second, both ways, over the last [`RATE_WINDOW`].
    pub rate: f64,
}

/// The relay at an instant, as the web admin reads it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RelaySnapshot {
    /// Whether the hub runs a relay (`--relay-public`).
    pub enabled: bool,
    pub max_sessions: usize,
    pub max_guests: usize,
    /// The oldest first.
    pub sessions: Vec<SessionSnapshot>,
    pub totals: Totals,
}

struct Guest {
    account: Uuid,
    /// Where its packets come from: the source of the first one, for good.
    addr: Option<SocketAddr>,
    last_seen: Instant,
    joined: Instant,
    arrived: Option<Instant>,
    /// Where it is on its own network, once its bridge said it can punch.
    candidates: Option<Candidates>,
    /// The punch id of its pair with the host, drawn at its first pairing.
    punch: Option<RelayToken>,
    pairings: u8,
    last_pairing: Option<Instant>,
}

struct Session {
    code: String,
    host_token: RelayToken,
    /// Where the host is: the source of its last `Hello`.
    host: Option<SocketAddr>,
    /// Where the host is on its own network, once its bridge said it can punch.
    host_candidates: Option<Candidates>,
    last_hello: Instant,
    guests: HashMap<RelayToken, Guest>,
    bucket: TokenBucket,
    opened: Instant,
    to_host: Flow,
    to_guests: Flow,
    throttled: u64,
    friends: u32,
    window: RateWindow,
}

impl Session {
    /// The `Close` of every peer whose address is known: the host and each guest.
    /// Tells the guest `token` and the host where to reach each other, when both said they
    /// can punch and the guest was paired less than [`MAX_PAIRINGS`] times, the last one at
    /// least [`PAIRING_EVERY`] ago. Their own networks' addresses only go to a peer behind the
    /// same public address: nobody else could reach them, and they say who is on a LAN.
    fn pair(
        &mut self,
        token: RelayToken,
        rng: &mut impl RngCore,
        now: Instant,
        out: &mut Vec<Outgoing>,
    ) {
        let (Some(host), Some(host_locals)) = (self.host, self.host_candidates) else {
            return;
        };
        let Some(guest) = self.guests.get_mut(&token) else {
            return;
        };
        let (Some(guest_at), Some(guest_locals)) = (guest.addr, guest.candidates) else {
            return;
        };
        let recent = guest
            .last_pairing
            .is_some_and(|last| now.saturating_duration_since(last) < PAIRING_EVERY);
        if guest.pairings >= MAX_PAIRINGS || recent {
            return;
        }
        guest.pairings += 1;
        guest.last_pairing = Some(now);
        let punch = *guest.punch.get_or_insert_with(|| {
            let mut bytes = [0; TOKEN_BYTES];
            rng.fill_bytes(&mut bytes);
            RelayToken(bytes)
        });
        let same_network = host.ip() == guest_at.ip();
        let account = guest.account;
        let reach = |public: SocketAddr, locals: Candidates, account| {
            let mut candidates = Candidates::of([public]);
            if same_network {
                for local in locals.iter() {
                    candidates.push(local);
                }
            }
            PeerInfo {
                punch,
                candidates,
                account,
            }
        };
        // the host learns which friend this is, the friend nothing of the host's account
        out.push(Outgoing::Peer {
            to: guest_at,
            token,
            peer: reach(host, host_locals, None),
        });
        out.push(Outgoing::Peer {
            to: host,
            token,
            peer: reach(guest_at, guest_locals, Some(account)),
        });
    }

    fn close_all(&self, out: &mut Vec<Outgoing>) {
        if let Some(to) = self.host {
            out.push(control(to, self.host_token, PacketKind::Close));
        }
        for (&token, guest) in &self.guests {
            if let Some(to) = guest.addr {
                out.push(control(to, token, PacketKind::Close));
            }
        }
    }
}

/// The datagram of a packet the relay makes itself: a control or a `Peer`, not a forward.
pub fn encode_outgoing(outgoing: &Outgoing) -> Option<Vec<u8>> {
    match *outgoing {
        Outgoing::Forward { .. } => None,
        Outgoing::Control { token, kind, .. } => Packet::control(token, kind).encode(),
        Outgoing::Peer { token, peer, .. } => {
            let payload = rustcraft_protocol::relay::encode_peer(&peer);
            Packet::with_payload(token, PacketKind::Peer, &payload).encode()
        }
    }
}

fn control(to: SocketAddr, token: RelayToken, kind: PacketKind) -> Outgoing {
    Outgoing::Control { to, token, kind }
}

/// The sessions of the relay, one per account at most.
pub struct Sessions {
    limits: Limits,
    /// Grows at each change an admin's page shows: a session or a guest that comes or goes.
    generation: u64,
    /// By the account that opened it.
    sessions: HashMap<Uuid, Session>,
    codes: HashMap<String, Uuid>,
    /// Every token, the host's and the guests', to the account of its session.
    tokens: HashMap<RelayToken, Uuid>,
    totals: Totals,
    /// The sessions ended since [`Sessions::take_closed`] last took them.
    closed: Vec<ClosedSession>,
    /// Draws the punch ids.
    rng: StdRng,
}

/// Seconds from `then` to `now`.
fn secs(now: Instant, then: Instant) -> u64 {
    now.saturating_duration_since(then).as_secs()
}

impl Sessions {
    pub fn new(max_sessions: usize) -> Self {
        Self {
            limits: Limits::defaults(max_sessions),
            generation: 0,
            sessions: HashMap::new(),
            codes: HashMap::new(),
            tokens: HashMap::new(),
            totals: Totals::default(),
            closed: Vec::new(),
            rng: StdRng::from_entropy(),
        }
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Takes `limits` from now on: the sessions open keep their guests, even over a lower
    /// most, and forward at the new rate.
    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
        for session in self.sessions.values_mut() {
            session.bucket.set_rate(limits.rate(), limits.burst());
        }
        self.generation += 1;
    }

    /// Grows at each change of the sessions or their guests that the admin's pages show.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether `account` has a session open.
    pub fn is_open(&self, account: Uuid) -> bool {
        self.sessions.contains_key(&account)
    }

    /// Counts a refusal decided outside the sessions (an address refused by the limiter, a
    /// code that does not parse).
    pub fn refuse(&mut self, why: Refusal) {
        let refused = &mut self.totals.refused;
        match why {
            Refusal::UnknownCode => refused.unknown_code += 1,
            Refusal::RateLimited => refused.rate_limited += 1,
            Refusal::SessionFull => refused.session_full += 1,
            Refusal::RelayFull => refused.relay_full += 1,
            Refusal::Paused => refused.paused += 1,
        }
    }

    pub fn totals(&self) -> Totals {
        self.totals
    }

    /// The sessions ended since the last call, which the history writes down.
    pub fn take_closed(&mut self) -> Vec<ClosedSession> {
        std::mem::take(&mut self.closed)
    }

    /// Gives back what [`Sessions::take_closed`] took and could not be written down, before
    /// those closed since, within [`MAX_CLOSED_KEPT`].
    pub fn put_back_closed(&mut self, mut closed: Vec<ClosedSession>) {
        closed.append(&mut self.closed);
        closed.truncate(MAX_CLOSED_KEPT);
        self.closed = closed;
    }

    /// The sessions and the totals at `now`: their hosts and guests by account, never a code
    /// nor a token, and what crossed, never what.
    pub fn snapshot(&self, now: Instant) -> RelaySnapshot {
        let mut sessions: Vec<SessionSnapshot> = self
            .sessions
            .iter()
            .map(|(&host, session)| {
                let mut guests: Vec<GuestSnapshot> = session
                    .guests
                    .values()
                    .map(|guest| GuestSnapshot {
                        account: guest.account,
                        joined_secs: secs(now, guest.joined),
                        arrived_secs: guest.arrived.map(|at| secs(now, at)),
                    })
                    .collect();
                guests.sort_by_key(|guest| {
                    (
                        guest.arrived_secs.is_none(),
                        std::cmp::Reverse(guest.arrived_secs),
                        std::cmp::Reverse(guest.joined_secs),
                        guest.account,
                    )
                });
                SessionSnapshot {
                    host,
                    open_secs: secs(now, session.opened),
                    heard_secs: session.host.map(|_| secs(now, session.last_hello)),
                    guests,
                    to_host: session.to_host,
                    to_guests: session.to_guests,
                    throttled: session.throttled,
                    rate: session.window.rate(now),
                }
            })
            .collect();
        sessions.sort_by_key(|s| (std::cmp::Reverse(s.open_secs), s.host));
        RelaySnapshot {
            enabled: true,
            max_sessions: self.limits.max_sessions,
            max_guests: self.limits.max_guests,
            sessions,
            totals: self.totals,
        }
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Opens a session for `account`, closing the one it had: its code and its host token.
    /// The packets to send tell the peers of the old session that it ended.
    pub fn open(
        &mut self,
        account: Uuid,
        rng: &mut impl RngCore,
        now: Instant,
        out: &mut Vec<Outgoing>,
    ) -> Result<(String, RelayToken), TooManySessions> {
        if self.limits.paused {
            self.refuse(Refusal::Paused);
            return Err(TooManySessions);
        }
        self.close(account, now, out);
        if self.sessions.len() >= self.limits.max_sessions {
            self.refuse(Refusal::RelayFull);
            return Err(TooManySessions);
        }
        let code = loop {
            let code: String = (0..CODE_LENGTH)
                .map(|_| CODE_ALPHABET[rng.gen_range(0..CODE_ALPHABET.len())] as char)
                .collect();
            if !self.codes.contains_key(&code) {
                break code;
            }
        };
        let host_token = self.new_token(rng);
        self.codes.insert(code.clone(), account);
        self.tokens.insert(host_token, account);
        self.sessions.insert(
            account,
            Session {
                code: code.clone(),
                host_token,
                host: None,
                host_candidates: None,
                last_hello: now,
                guests: HashMap::new(),
                bucket: TokenBucket::with_rate(now, self.limits.rate(), self.limits.burst()),
                opened: now,
                to_host: Flow::default(),
                to_guests: Flow::default(),
                throttled: 0,
                friends: 0,
                window: RateWindow::new(now),
            },
        );
        self.totals.sessions_opened += 1;
        self.generation += 1;
        Ok((code, host_token))
    }

    /// A guest token, for the account `guest`, for the session of `code` (as
    /// `relay::parse_code` gives it).
    pub fn join(
        &mut self,
        code: &str,
        guest: Uuid,
        rng: &mut impl RngCore,
        now: Instant,
    ) -> Result<RelayToken, JoinError> {
        let Some(&account) = self.codes.get(code) else {
            self.refuse(Refusal::UnknownCode);
            return Err(JoinError::UnknownCode);
        };
        self.admit(account, guest, rng, now)
    }

    /// A guest token, for the account `guest`, for the session of the account `host`, without
    /// its code: a friend joining a friend (`crate::friends`), whom the caller checked. A guest
    /// that has a token in that session already gets a new one in its place, which takes no
    /// more room: the old one dies, and the host is told when its guest had come.
    pub fn join_host(
        &mut self,
        host: Uuid,
        guest: Uuid,
        rng: &mut impl RngCore,
        now: Instant,
        out: &mut Vec<Outgoing>,
    ) -> Result<RelayToken, JoinError> {
        let Some(session) = self.sessions.get_mut(&host) else {
            return Err(JoinError::NotHosting);
        };
        let before: Vec<RelayToken> = session
            .guests
            .iter()
            .filter(|(_, known)| known.account == guest)
            .map(|(&token, _)| token)
            .collect();
        for token in before {
            if let Some(old) = session.guests.remove(&token) {
                if let (Some(to), Some(_)) = (session.host, old.addr) {
                    out.push(control(to, token, PacketKind::Close));
                }
            }
            self.tokens.remove(&token);
            self.generation += 1;
        }
        self.admit(host, guest, rng, now)
    }

    /// Of the sessions where one of `accounts` is the host or a guest, what the friends' lists
    /// read (`crate::friends::presence`): a few sessions at most, under the lock for as short as
    /// it takes, where [`Sessions::snapshot`] would copy them all.
    pub fn friends_of(&self, accounts: &[Uuid]) -> Vec<FriendSession> {
        self.sessions
            .iter()
            .filter(|(host, session)| {
                accounts.contains(host)
                    || session
                        .guests
                        .values()
                        .any(|guest| accounts.contains(&guest.account))
            })
            .map(|(&host, session)| FriendSession {
                host,
                guests: session
                    .guests
                    .values()
                    .map(|guest| (guest.account, guest.arrived.is_some()))
                    .collect(),
                room: session.guests.len() < self.limits.max_guests,
                max: self.limits.max_guests,
            })
            .collect()
    }

    /// A guest token for `guest` in the session of `account`, which is open, within its most.
    fn admit(
        &mut self,
        account: Uuid,
        guest: Uuid,
        rng: &mut impl RngCore,
        now: Instant,
    ) -> Result<RelayToken, JoinError> {
        if self.sessions[&account].guests.len() >= self.limits.max_guests {
            self.refuse(Refusal::SessionFull);
            return Err(JoinError::SessionFull);
        }
        let token = self.new_token(rng);
        self.tokens.insert(token, account);
        let guest = Guest {
            account: guest,
            addr: None,
            last_seen: now,
            joined: now,
            arrived: None,
            candidates: None,
            punch: None,
            pairings: 0,
            last_pairing: None,
        };
        self.sessions
            .get_mut(&account)
            .unwrap()
            .guests
            .insert(token, guest);
        self.generation += 1;
        Ok(token)
    }

    /// Closes the session of `account`, if any, at `now`: its tokens die, and its peers are
    /// told.
    pub fn close(&mut self, account: Uuid, now: Instant, out: &mut Vec<Outgoing>) {
        let Some(session) = self.sessions.remove(&account) else {
            return;
        };
        session.close_all(out);
        self.generation += 1;
        if self.closed.len() < MAX_CLOSED_KEPT {
            self.closed.push(ClosedSession {
                opened: session.opened,
                closed: now,
                friends: session.friends,
                bytes: session.to_host.bytes + session.to_guests.bytes,
            });
        }
        self.codes.remove(&session.code);
        self.tokens.remove(&session.host_token);
        for token in session.guests.keys() {
            self.tokens.remove(token);
        }
    }

    /// Routes a datagram from `from`: what to send, nothing for a datagram dropped (malformed,
    /// of an unknown token, from the wrong address, or over the session's rate).
    pub fn route(&mut self, from: SocketAddr, bytes: &[u8], now: Instant) -> Vec<Outgoing> {
        let mut out = Vec::new();
        let Some(packet) = Packet::decode(bytes) else {
            return out;
        };
        let Some(&account) = self.tokens.get(&packet.token) else {
            return out;
        };
        let session = self.sessions.get_mut(&account).unwrap();
        if packet.token == session.host_token {
            match packet.kind {
                PacketKind::Hello => {
                    // The host's address may change with its carrier's NAT: the last Hello wins.
                    session.host = Some(from);
                    session.last_hello = now;
                    out.push(control(from, packet.token, PacketKind::Hello));
                }
                PacketKind::Close if session.host == Some(from) => {
                    self.close(account, now, &mut out);
                }
                PacketKind::Candidates if session.host == Some(from) => {
                    if let Some(candidates) = decode_candidates(packet.payload) {
                        session.host_candidates = Some(candidates);
                        let guests: Vec<RelayToken> = session.guests.keys().copied().collect();
                        for guest in guests {
                            session.pair(guest, &mut self.rng, now, &mut out);
                        }
                    }
                }
                // The host's data always names the guest it goes to; the rest is not for the
                // relay.
                _ => {}
            }
            return out;
        }
        let guest = session.guests.get_mut(&packet.token).unwrap();
        if session.host == Some(from) && guest.addr != Some(from) {
            // From the host, to this guest.
            let Some(to) = guest.addr else {
                return out;
            };
            match packet.kind {
                PacketKind::Data => {
                    if session.bucket.take(bytes.len(), now) {
                        out.push(Outgoing::Forward { to });
                        session.to_guests.add(bytes.len());
                        session.window.add(bytes.len(), now);
                        self.totals.relayed.add(bytes.len());
                    } else {
                        session.throttled += 1;
                    }
                }
                PacketKind::Close => {
                    out.push(Outgoing::Forward { to });
                    session.to_guests.add(bytes.len());
                    session.window.add(bytes.len(), now);
                    self.totals.relayed.add(bytes.len());
                    session.guests.remove(&packet.token);
                    self.tokens.remove(&packet.token);
                    self.generation += 1;
                }
                _ => {}
            }
            return out;
        }
        // From the guest, whose address is the first one it sent from.
        match guest.addr {
            None => {
                guest.addr = Some(from);
                guest.arrived = Some(now);
                session.friends += 1;
                self.generation += 1;
            }
            Some(addr) if addr != from => return out,
            Some(_) => {}
        }
        guest.last_seen = now;
        match packet.kind {
            PacketKind::Data => {
                if let Some(to) = session.host {
                    if session.bucket.take(bytes.len(), now) {
                        out.push(Outgoing::Forward { to });
                        session.to_host.add(bytes.len());
                        session.window.add(bytes.len(), now);
                        self.totals.relayed.add(bytes.len());
                    } else {
                        session.throttled += 1;
                    }
                }
            }
            PacketKind::Hello => out.push(control(from, packet.token, PacketKind::Hello)),
            PacketKind::Candidates => {
                if let Some(candidates) = decode_candidates(packet.payload) {
                    guest.candidates = Some(candidates);
                    session.pair(packet.token, &mut self.rng, now, &mut out);
                }
            }
            PacketKind::Peer | PacketKind::Punch | PacketKind::PunchAck => {}
            PacketKind::Close => {
                if let Some(to) = session.host {
                    out.push(Outgoing::Forward { to });
                    session.to_host.add(bytes.len());
                    session.window.add(bytes.len(), now);
                    self.totals.relayed.add(bytes.len());
                }
                session.guests.remove(&packet.token);
                self.tokens.remove(&packet.token);
                self.generation += 1;
            }
        }
        out
    }

    /// Closes the sessions whose host is silent, and forgets the silent guests, telling the
    /// host which.
    pub fn expire(&mut self, now: Instant) -> Vec<Outgoing> {
        let mut out = Vec::new();
        let idle = self.limits.idle();
        let silent: Vec<Uuid> = self
            .sessions
            .iter()
            .filter(|(_, s)| now.saturating_duration_since(s.last_hello) >= idle)
            .map(|(&account, _)| account)
            .collect();
        for account in silent {
            self.close(account, now, &mut out);
        }
        let mut forgotten = 0;
        for session in self.sessions.values_mut() {
            let host = session.host;
            session.guests.retain(|&token, guest| {
                let alive = now.saturating_duration_since(guest.last_seen) < idle;
                if !alive {
                    forgotten += 1;
                    self.tokens.remove(&token);
                    if let (Some(to), Some(_)) = (host, guest.addr) {
                        out.push(control(to, token, PacketKind::Close));
                    }
                }
                alive
            });
        }
        self.generation += forgotten;
        out
    }

    /// A token no session uses.
    fn new_token(&self, rng: &mut impl RngCore) -> RelayToken {
        loop {
            let mut bytes = [0; TOKEN_BYTES];
            rng.fill_bytes(&mut bytes);
            let token = RelayToken(bytes);
            if !self.tokens.contains_key(&token) {
                return token;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};
    use rustcraft_protocol::relay::{parse_code, MAX_PAYLOAD_BYTES};

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::from(([203, 0, 113, 1], port))
    }

    const HOST: u16 = 1000;
    /// The account of the guests.
    const GUEST: Uuid = Uuid::from_u128(500);

    struct World {
        sessions: Sessions,
        rng: StdRng,
        start: Instant,
    }

    impl World {
        fn new() -> Self {
            Self {
                sessions: Sessions::new(MAX_SESSIONS),
                rng: StdRng::seed_from_u64(7),
                start: Instant::now(),
            }
        }

        fn at(&self, secs: u64) -> Instant {
            self.start + Duration::from_secs(secs)
        }

        fn open(&mut self, account: u128) -> (String, RelayToken) {
            let now = self.start;
            self.sessions
                .open(
                    Uuid::from_u128(account),
                    &mut self.rng,
                    now,
                    &mut Vec::new(),
                )
                .unwrap()
        }

        fn join(&mut self, code: &str) -> Result<RelayToken, JoinError> {
            let now = self.start;
            self.sessions.join(code, GUEST, &mut self.rng, now)
        }

        fn send(&mut self, from: u16, packet: Packet, secs: u64) -> Vec<Outgoing> {
            self.send_from(addr(from), packet, secs)
        }

        fn send_from(&mut self, from: SocketAddr, packet: Packet, secs: u64) -> Vec<Outgoing> {
            let now = self.at(secs);
            self.sessions.route(from, &packet.encode().unwrap(), now)
        }

        /// The `Candidates` of `token` from `from`, where it is `local` on its own network.
        fn candidates(
            &mut self,
            from: SocketAddr,
            token: RelayToken,
            local: &str,
            secs: u64,
        ) -> Vec<Outgoing> {
            let payload = rustcraft_protocol::relay::encode_candidates(&Candidates::of([local
                .parse()
                .unwrap()]));
            self.send_from(
                from,
                Packet::with_payload(token, PacketKind::Candidates, &payload),
                secs,
            )
        }

        /// A session whose host said hello from `HOST`, and one guest.
        fn hosted(&mut self) -> (RelayToken, RelayToken) {
            let (code, host) = self.open(1);
            self.send(HOST, Packet::control(host, PacketKind::Hello), 0);
            (host, self.join(&code).unwrap())
        }
    }

    fn forward(port: u16) -> Vec<Outgoing> {
        vec![Outgoing::Forward { to: addr(port) }]
    }

    fn close(port: u16, token: RelayToken) -> Outgoing {
        control(addr(port), token, PacketKind::Close)
    }

    /// The `Peer`s of `out`: to whom, and the addresses they name.
    fn peers(out: &[Outgoing]) -> Vec<(SocketAddr, RelayToken, PeerInfo)> {
        out.iter()
            .filter_map(|outgoing| match *outgoing {
                Outgoing::Peer { to, token, peer } => Some((to, token, peer)),
                _ => None,
            })
            .collect()
    }

    /// A guest behind another public address than the host's.
    fn far_guest() -> SocketAddr {
        "198.51.100.7:6000".parse().unwrap()
    }

    #[test]
    fn a_host_and_a_guest_that_can_punch_are_told_where_to_reach_each_other() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        assert!(peers(&world.candidates(addr(HOST), host, "192.168.1.10:5000", 0)).is_empty());
        let out = world.candidates(far_guest(), guest, "10.0.0.4:6000", 0);
        let peers = peers(&out);
        assert_eq!(peers.len(), 2, "one to each side");
        let to_guest = peers.iter().find(|(to, ..)| *to == far_guest()).unwrap();
        let to_host = peers.iter().find(|(to, ..)| *to == addr(HOST)).unwrap();
        assert_eq!(to_guest.1, guest, "both name the pair by the guest token");
        assert_eq!(to_host.1, guest);
        assert_eq!(
            to_guest.2.punch, to_host.2.punch,
            "one punch id for the pair"
        );
        assert_ne!(to_guest.2.punch, guest, "never the guest token");
        // each learns where the relay sees the other, and not its own network's addresses
        assert_eq!(
            to_guest.2.candidates.iter().collect::<Vec<_>>(),
            vec![addr(HOST)]
        );
        assert_eq!(
            to_host.2.candidates.iter().collect::<Vec<_>>(),
            vec![far_guest()]
        );
        assert_eq!(
            to_host.2.account,
            Some(GUEST),
            "the host learns which friend"
        );
        assert_eq!(to_guest.2.account, None);
    }

    #[test]
    fn behind_the_same_public_address_the_local_ones_are_given_too() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        world.candidates(addr(HOST), host, "192.168.1.10:5000", 0);
        let out = world.candidates(addr(2000), guest, "192.168.1.11:6000", 0);
        let to_guest = peers(&out)
            .into_iter()
            .find(|(to, ..)| *to == addr(2000))
            .unwrap();
        let named: Vec<_> = to_guest.2.candidates.iter().collect();
        assert_eq!(named[0], addr(HOST), "the public one first");
        assert!(named.contains(&"192.168.1.10:5000".parse().unwrap()));
    }

    #[test]
    fn a_side_that_cannot_punch_is_never_paired() {
        // a host of before: its guest that can punch stays on the relay
        let mut world = World::new();
        let (_, guest) = world.hosted();
        assert!(peers(&world.candidates(far_guest(), guest, "10.0.0.4:6000", 0)).is_empty());
        // a guest of before, which never says it can punch
        let mut world = World::new();
        let (host, guest) = world.hosted();
        world.send_from(far_guest(), Packet::control(guest, PacketKind::Hello), 0);
        assert!(peers(&world.candidates(addr(HOST), host, "192.168.1.10:5000", 0)).is_empty());
    }

    #[test]
    fn a_guest_is_paired_a_few_times_at_most_and_never_in_a_burst() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        world.candidates(addr(HOST), host, "192.168.1.10:5000", 0);
        let mut ids = Vec::new();
        let mut pairings = 0;
        for secs in 0..20 {
            for _ in 0..5 {
                let out = world.candidates(far_guest(), guest, "10.0.0.4:6000", secs);
                if let Some((_, _, peer)) = peers(&out).first() {
                    pairings += 1;
                    ids.push(peer.punch);
                }
            }
        }
        assert!(pairings > 1, "a lost Peer is sent again");
        assert!(pairings <= usize::from(MAX_PAIRINGS));
        ids.dedup();
        assert_eq!(ids.len(), 1, "the pair keeps its punch id");
    }

    #[test]
    fn candidates_from_anywhere_but_the_known_address_are_dropped() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        world.send_from(far_guest(), Packet::control(guest, PacketKind::Hello), 0);
        // someone who knows the tokens, elsewhere: nothing goes to it, nor pairs anybody
        let elsewhere: SocketAddr = "192.0.2.66:7000".parse().unwrap();
        assert!(world
            .candidates(elsewhere, host, "10.0.0.1:1", 0)
            .is_empty());
        assert!(world
            .candidates(elsewhere, guest, "10.0.0.1:1", 0)
            .is_empty());
        world.candidates(addr(HOST), host, "192.168.1.10:5000", 0);
        let out = world.candidates(far_guest(), guest, "10.0.0.4:6000", 0);
        assert!(peers(&out).iter().all(|(to, ..)| *to != elsewhere));
    }

    #[test]
    fn candidates_of_another_version_are_ignored() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        world.candidates(addr(HOST), host, "192.168.1.10:5000", 0);
        let mut payload =
            rustcraft_protocol::relay::encode_candidates(&Candidates::of(["10.0.0.4:6000"
                .parse()
                .unwrap()]));
        payload[0] += 1;
        let out = world.send_from(
            far_guest(),
            Packet::with_payload(guest, PacketKind::Candidates, &payload),
            0,
        );
        assert!(peers(&out).is_empty());
    }

    #[test]
    fn a_peer_reads_back_as_the_bridges_decode_it() {
        let peer = PeerInfo {
            punch: RelayToken([3; TOKEN_BYTES]),
            candidates: Candidates::of([addr(HOST)]),
            account: Some(GUEST),
        };
        let token = RelayToken([4; TOKEN_BYTES]);
        let bytes = encode_outgoing(&Outgoing::Peer {
            to: addr(HOST),
            token,
            peer,
        })
        .unwrap();
        let packet = Packet::decode(&bytes).unwrap();
        assert_eq!((packet.token, packet.kind), (token, PacketKind::Peer));
        assert_eq!(
            rustcraft_protocol::relay::decode_peer(packet.payload),
            Some(peer)
        );
    }

    #[test]
    fn a_code_is_of_the_alphabet_and_reads_back() {
        let mut world = World::new();
        let (code, _) = world.open(1);
        assert_eq!(parse_code(&code).as_deref(), Some(code.as_str()));
    }

    #[test]
    fn a_hello_of_the_host_is_answered_and_tells_where_it_is() {
        let mut world = World::new();
        let (_, host) = world.open(1);
        assert_eq!(
            world.send(HOST, Packet::control(host, PacketKind::Hello), 0),
            vec![control(addr(HOST), host, PacketKind::Hello)]
        );
    }

    #[test]
    fn packets_cross_both_ways_with_the_guest_token() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        // The guest's first packet locks its address and goes to the host as it is.
        assert_eq!(
            world.send(2000, Packet::data(guest, &[1, 2]), 1),
            forward(HOST)
        );
        // The host's packets with the guest's token go to the guest.
        assert_eq!(
            world.send(HOST, Packet::data(guest, &[3]), 1),
            forward(2000)
        );
        // From anywhere else, the guest's token is dropped.
        assert_eq!(world.send(2001, Packet::data(guest, &[1]), 1), vec![]);
        // The host's own token carries no data.
        assert_eq!(world.send(HOST, Packet::data(host, &[1]), 1), vec![]);
    }

    #[test]
    fn the_host_never_reaches_a_guest_before_it_spoke() {
        let mut world = World::new();
        let (_, guest) = world.hosted();
        assert_eq!(world.send(HOST, Packet::data(guest, &[3]), 1), vec![]);
        // and the guest's address is not taken from the host's packet
        assert_eq!(
            world.send(2000, Packet::data(guest, &[1]), 1),
            forward(HOST)
        );
    }

    #[test]
    fn a_guest_waits_for_the_host_hello() {
        let mut world = World::new();
        let (code, host) = world.open(1);
        let guest = world.join(&code).unwrap();
        assert_eq!(world.send(2000, Packet::data(guest, &[1]), 0), vec![]);
        assert_eq!(
            world.send(2000, Packet::control(guest, PacketKind::Hello), 0),
            vec![control(addr(2000), guest, PacketKind::Hello)]
        );
        world.send(HOST, Packet::control(host, PacketKind::Hello), 0);
        assert_eq!(
            world.send(2000, Packet::data(guest, &[1]), 0),
            forward(HOST)
        );
    }

    #[test]
    fn unknown_tokens_and_malformed_packets_are_dropped() {
        let mut world = World::new();
        world.hosted();
        let stranger = RelayToken([9; TOKEN_BYTES]);
        assert_eq!(world.send(3000, Packet::data(stranger, &[1]), 0), vec![]);
        let now = world.at(0);
        assert_eq!(world.sessions.route(addr(3000), &[1, 2, 3], now), vec![]);
    }

    #[test]
    fn the_host_address_follows_its_hellos() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        world.send(2000, Packet::data(guest, &[1]), 0);
        world.send(HOST + 1, Packet::control(host, PacketKind::Hello), 1);
        assert_eq!(
            world.send(2000, Packet::data(guest, &[1]), 1),
            forward(HOST + 1)
        );
        assert_eq!(world.send(HOST, Packet::data(guest, &[1]), 1), vec![]);
        assert_eq!(
            world.send(HOST + 1, Packet::data(guest, &[1]), 1),
            forward(2000)
        );
    }

    #[test]
    fn a_session_takes_four_guests() {
        let mut world = World::new();
        let (code, _) = world.open(1);
        for _ in 0..MAX_GUESTS {
            world.join(&code).unwrap();
        }
        assert_eq!(world.join(&code), Err(JoinError::SessionFull));
        assert_eq!(world.join("ZZZZZZ"), Err(JoinError::UnknownCode));
    }

    #[test]
    fn a_friend_joins_a_host_without_its_code_within_its_guests() {
        let mut world = World::new();
        let (code, host_token) = world.open(1);
        world.send(HOST, Packet::control(host_token, PacketKind::Hello), 0);
        let host = Uuid::from_u128(1);
        let friend = Uuid::from_u128(7);
        let now = world.start;
        let mut out = Vec::new();
        let join_host = |world: &mut World, account: Uuid, out: &mut Vec<Outgoing>| {
            world
                .sessions
                .join_host(account, friend, &mut world.rng, now, out)
        };
        let first = join_host(&mut world, host, &mut out).unwrap();
        // the token is a guest's of that session, as one given for the code
        assert_eq!(world.sessions.tokens.get(&first), Some(&host));
        world.send(2000, Packet::data(first, &[1]), 0);
        // joining again replaces it, taking no more room; the host is told the old one ended
        let second = join_host(&mut world, host, &mut out).unwrap();
        assert_ne!(first, second);
        assert!(!world.sessions.tokens.contains_key(&first));
        assert_eq!(out, vec![close(HOST, first)]);
        let seen = world.sessions.friends_of(&[friend]);
        assert_eq!(seen.len(), 1);
        assert_eq!(
            (seen[0].host, seen[0].guests.clone()),
            (host, vec![(friend, false)])
        );
        for _ in 1..MAX_GUESTS {
            world.join(&code).unwrap();
        }
        assert!(!world.sessions.friends_of(&[host])[0].room);
        let stranger = Uuid::from_u128(8);
        assert_eq!(
            world
                .sessions
                .join_host(host, stranger, &mut world.rng, now, &mut out),
            Err(JoinError::SessionFull)
        );
        // the friend who is in already still gets a new token
        assert!(join_host(&mut world, host, &mut out).is_ok());
        assert!(world.sessions.friends_of(&[stranger]).is_empty());
        assert_eq!(
            join_host(&mut world, Uuid::from_u128(2), &mut out),
            Err(JoinError::NotHosting)
        );
    }

    #[test]
    fn the_hub_holds_at_most_its_sessions() {
        let mut world = World::new();
        world.sessions = Sessions::new(2);
        world.open(1);
        world.open(2);
        let now = world.start;
        let refused = world
            .sessions
            .open(Uuid::from_u128(3), &mut world.rng, now, &mut Vec::new());
        assert_eq!(refused, Err(TooManySessions));
        // Opening again replaces: it takes no more room.
        world.open(1);
        assert_eq!(world.sessions.len(), 2);
    }

    #[test]
    fn opening_again_ends_the_old_session() {
        let mut world = World::new();
        let (code, host) = world.hosted_with_guest_at(2000);
        let mut out = Vec::new();
        let now = world.start;
        let (new_code, new_host) = world
            .sessions
            .open(Uuid::from_u128(1), &mut world.rng, now, &mut out)
            .unwrap();
        assert_ne!(new_code, code);
        assert_ne!(new_host, host);
        assert_eq!(out.len(), 2, "the old host and its guest are told: {out:?}");
        assert!(out.contains(&close(HOST, host)));
        assert_eq!(world.join(&code), Err(JoinError::UnknownCode));
        assert_eq!(
            world.send(HOST, Packet::control(host, PacketKind::Hello), 0),
            vec![]
        );
    }

    impl World {
        fn hosted_with_guest_at(&mut self, port: u16) -> (String, RelayToken) {
            let (code, host) = self.open(1);
            self.send(HOST, Packet::control(host, PacketKind::Hello), 0);
            let guest = self.join(&code).unwrap();
            self.send(port, Packet::data(guest, &[1]), 0);
            (code, host)
        }
    }

    #[test]
    fn closing_kills_the_tokens_and_tells_the_peers() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        world.send(2000, Packet::data(guest, &[1]), 0);
        let mut out = Vec::new();
        world
            .sessions
            .close(Uuid::from_u128(1), world.start, &mut out);
        out.sort_by_key(|o| format!("{o:?}"));
        let mut expected = vec![close(HOST, host), close(2000, guest)];
        expected.sort_by_key(|o| format!("{o:?}"));
        assert_eq!(out, expected);
        assert!(world.sessions.tokens.is_empty() && world.sessions.codes.is_empty());
        assert_eq!(world.send(2000, Packet::data(guest, &[1]), 0), vec![]);
    }

    #[test]
    fn a_close_of_the_host_ends_the_session_only_from_its_address() {
        let mut world = World::new();
        let (host, _) = world.hosted();
        assert_eq!(
            world.send(4000, Packet::control(host, PacketKind::Close), 0),
            vec![]
        );
        assert_eq!(world.sessions.len(), 1);
        world.send(HOST, Packet::control(host, PacketKind::Close), 0);
        assert!(world.sessions.is_empty());
    }

    #[test]
    fn a_guest_leaves_or_is_sent_away_with_a_close() {
        let mut world = World::new();
        let (_, guest) = world.hosted();
        world.send(2000, Packet::data(guest, &[1]), 0);
        assert_eq!(
            world.send(2000, Packet::control(guest, PacketKind::Close), 0),
            forward(HOST)
        );
        assert_eq!(world.send(2000, Packet::data(guest, &[1]), 0), vec![]);

        let code = world
            .sessions
            .sessions
            .values()
            .next()
            .unwrap()
            .code
            .clone();
        let other = world.join(&code).unwrap();
        world.send(2002, Packet::data(other, &[1]), 0);
        assert_eq!(
            world.send(HOST, Packet::control(other, PacketKind::Close), 0),
            forward(2002)
        );
        assert_eq!(world.send(2002, Packet::data(other, &[1]), 0), vec![]);
        assert!(world
            .sessions
            .sessions
            .values()
            .next()
            .unwrap()
            .guests
            .is_empty());
    }

    #[test]
    fn a_silent_host_ends_its_session_after_a_minute() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        world.send(2000, Packet::data(guest, &[1]), 0);
        world.send(HOST, Packet::control(host, PacketKind::Hello), 30);
        world.send(2000, Packet::data(guest, &[1]), 60);
        assert!(world.sessions.expire(world.at(89)).is_empty());
        let mut out = world.sessions.expire(world.at(90));
        out.sort_by_key(|o| format!("{o:?}"));
        let mut expected = vec![close(HOST, host), close(2000, guest)];
        expected.sort_by_key(|o| format!("{o:?}"));
        assert_eq!(out, expected);
        assert!(world.sessions.is_empty() && world.sessions.tokens.is_empty());
    }

    #[test]
    fn a_silent_guest_is_forgotten_after_a_minute() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        let code = world
            .sessions
            .sessions
            .values()
            .next()
            .unwrap()
            .code
            .clone();
        let unused = world.join(&code).unwrap();
        world.send(2000, Packet::data(guest, &[1]), 10);
        world.send(HOST, Packet::control(host, PacketKind::Hello), 50);
        // The token never used goes quietly; the host hears of the guest that went silent.
        assert!(world.sessions.expire(world.at(60)).is_empty());
        assert!(!world.sessions.tokens.contains_key(&unused));
        assert_eq!(
            world.sessions.expire(world.at(70)),
            vec![close(HOST, guest)]
        );
        assert_eq!(world.send(2000, Packet::data(guest, &[1]), 70), vec![]);
        assert_eq!(world.sessions.len(), 1);
    }

    #[test]
    fn a_session_forwards_at_most_its_rate() {
        let mut world = World::new();
        let (_, guest) = world.hosted();
        let payload = [0u8; MAX_PAYLOAD_BYTES];
        let packet = HEADER + MAX_PAYLOAD_BYTES;
        let burst = (BURST_BYTES as usize) / packet;
        for _ in 0..burst {
            assert_eq!(
                world.send(2000, Packet::data(guest, &payload), 0),
                forward(HOST)
            );
        }
        assert_eq!(world.send(2000, Packet::data(guest, &payload), 0), vec![]);
        // One second later, a second's worth more, not beyond the burst.
        let refill = (RATE_BYTES_PER_SEC.min(BURST_BYTES) as usize) / packet;
        let mut sent = 0;
        while !world
            .send(2000, Packet::data(guest, &payload), 1)
            .is_empty()
        {
            sent += 1;
        }
        assert!((refill - 1..=refill).contains(&sent), "{sent} for {refill}");
        // The Hellos are not counted.
        assert!(!world
            .send(2000, Packet::control(guest, PacketKind::Hello), 1)
            .is_empty());
    }

    const HEADER: usize = rustcraft_protocol::relay::HEADER_BYTES;

    #[test]
    fn a_bucket_refills_at_its_rate_up_to_its_burst() {
        let start = Instant::now();
        let mut bucket = TokenBucket::full(start);
        assert!(bucket.take(BURST_BYTES as usize, start));
        assert!(!bucket.take(1, start));
        let half = start + Duration::from_millis(250);
        assert!(bucket.take((RATE_BYTES_PER_SEC / 4.0) as usize, half));
        assert!(!bucket.take(1024, half));
        let later = start + Duration::from_secs(3600);
        assert!(bucket.take(BURST_BYTES as usize, later));
        assert!(!bucket.take(1, later));
    }

    #[test]
    fn the_relay_counts_what_crosses_each_way_never_what_it_is() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        world.send(2000, Packet::data(guest, &[1, 2, 3]), 1);
        world.send(2000, Packet::data(guest, &[1]), 2);
        world.send(HOST, Packet::data(guest, &[9; 10]), 2);
        // neither the Hellos nor the dropped packets count
        world.send(HOST, Packet::control(host, PacketKind::Hello), 3);
        world.send(2001, Packet::data(guest, &[1]), 3);
        let snapshot = world.sessions.snapshot(world.at(5));
        let session = &snapshot.sessions[0];
        assert_eq!(session.host, Uuid::from_u128(1));
        assert_eq!(
            session.to_host,
            Flow {
                bytes: (2 * HEADER + 4) as u64,
                packets: 2
            }
        );
        assert_eq!(
            session.to_guests,
            Flow {
                bytes: (HEADER + 10) as u64,
                packets: 1
            }
        );
        assert_eq!(session.open_secs, 5);
        assert_eq!(session.heard_secs, Some(2));
        assert_eq!(
            session.guests,
            vec![GuestSnapshot {
                account: GUEST,
                joined_secs: 5,
                arrived_secs: Some(4),
            }]
        );
        assert_eq!(
            snapshot.totals.relayed,
            Flow {
                bytes: (3 * HEADER + 14) as u64,
                packets: 3
            }
        );
        assert_eq!(snapshot.totals.sessions_opened, 1);
        // nothing of a code or a token in what the admin reads
        let code = world
            .sessions
            .sessions
            .values()
            .next()
            .unwrap()
            .code
            .clone();
        let json = serde_json::to_string(&snapshot).unwrap();
        assert!(!json.contains(&code), "{json}");
        for token in [host, guest] {
            let hex: String = token.0.iter().map(|b| format!("{b:02x}")).collect();
            assert!(!json.contains(&hex), "{json}");
        }
    }

    #[test]
    fn a_guest_counts_once_it_spoke_and_a_closed_session_leaves_its_totals() {
        let mut world = World::new();
        let (code, _) = world.open(1);
        let host = world.sessions.sessions.values().next().unwrap().host_token;
        world.send(HOST, Packet::control(host, PacketKind::Hello), 0);
        let first = world.join(&code).unwrap();
        let _never = world.join(&code).unwrap();
        let snapshot = world.sessions.snapshot(world.at(0));
        assert!(snapshot.sessions[0]
            .guests
            .iter()
            .all(|guest| guest.arrived_secs.is_none()));
        world.send(2000, Packet::data(first, &[1, 2]), 10);
        world.send(2000, Packet::data(first, &[1, 2]), 11);
        assert!(world.sessions.take_closed().is_empty());
        let mut out = Vec::new();
        world
            .sessions
            .close(Uuid::from_u128(1), world.at(70), &mut out);
        let closed = world.sessions.take_closed();
        assert_eq!(
            closed,
            vec![ClosedSession {
                opened: world.at(0),
                closed: world.at(70),
                friends: 1,
                bytes: 2 * (HEADER as u64 + 2),
            }]
        );
        assert!(world.sessions.take_closed().is_empty());
        // and a session that ends by itself is written down too
        world.hosted();
        world.sessions.expire(world.at(200));
        assert_eq!(world.sessions.take_closed().len(), 1);
        assert_eq!(world.sessions.totals().sessions_opened, 2);
    }

    #[test]
    fn the_refusals_are_counted_by_cause() {
        let mut world = World::new();
        world.sessions = Sessions::new(1);
        let (code, _) = world.open(1);
        for _ in 0..MAX_GUESTS {
            world.join(&code).unwrap();
        }
        assert_eq!(world.join(&code), Err(JoinError::SessionFull));
        assert_eq!(world.join("ZZZZZZ"), Err(JoinError::UnknownCode));
        assert_eq!(world.join("ZZZZZZ"), Err(JoinError::UnknownCode));
        let now = world.start;
        assert_eq!(
            world
                .sessions
                .open(Uuid::from_u128(2), &mut world.rng, now, &mut Vec::new()),
            Err(TooManySessions)
        );
        world.sessions.refuse(Refusal::RateLimited);
        assert_eq!(
            world.sessions.totals().refused,
            Refusals {
                unknown_code: 2,
                rate_limited: 1,
                session_full: 1,
                relay_full: 1,
                paused: 0,
            }
        );
    }

    #[test]
    fn the_rate_is_over_the_last_ten_seconds_and_falls_when_quiet() {
        let mut world = World::new();
        let (_, guest) = world.hosted();
        let payload = [0u8; 100];
        let packet = (HEADER + 100) as f64;
        for second in 0..10 {
            for _ in 0..10 {
                world.send(2000, Packet::data(guest, &payload), second);
            }
        }
        let rate = |world: &World, secs| world.sessions.snapshot(world.at(secs)).sessions[0].rate;
        // the first window is under way: nothing measured yet
        assert_eq!(rate(&world, 9), 0.0);
        // 100 packets over its 10 seconds
        assert!((rate(&world, 10) - 10.0 * packet).abs() < 1e-6);
        world.send(2000, Packet::data(guest, &payload), 10);
        assert!((rate(&world, 15) - 10.0 * packet).abs() < 1e-6);
        // a quiet session falls towards 0
        assert!(rate(&world, 30) < packet / 10.0);
        // the packets over the rate are counted apart
        let big = [0u8; MAX_PAYLOAD_BYTES];
        while !world.send(2000, Packet::data(guest, &big), 40).is_empty() {}
        assert_eq!(
            world.sessions.snapshot(world.at(40)).sessions[0].throttled,
            1
        );
    }

    #[test]
    fn the_limits_stay_within_their_bounds() {
        let fine = Limits::defaults(MAX_SESSIONS);
        assert_eq!(fine.check(), Ok(()));
        assert_eq!(fine.rate(), RATE_BYTES_PER_SEC);
        assert_eq!(fine.burst(), BURST_BYTES);
        assert_eq!(fine.idle(), IDLE_TIMEOUT);
        for wrong in [
            Limits {
                max_sessions: 0,
                ..fine
            },
            Limits {
                max_sessions: 501,
                ..fine
            },
            Limits {
                max_guests: 0,
                ..fine
            },
            Limits {
                max_guests: 5,
                ..fine
            },
            Limits {
                rate_kib: 127,
                ..fine
            },
            Limits {
                rate_kib: 8193,
                ..fine
            },
            Limits {
                idle_secs: 29,
                ..fine
            },
            Limits {
                idle_secs: 601,
                ..fine
            },
        ] {
            assert!(wrong.check().is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_pause_refuses_new_invites_and_keeps_those_open() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        let code = world
            .sessions
            .sessions
            .values()
            .next()
            .unwrap()
            .code
            .clone();
        let paused = Limits {
            paused: true,
            ..world.sessions.limits()
        };
        world.sessions.set_limits(paused);
        let now = world.start;
        let mut out = Vec::new();
        // neither a new one nor the same host again, which would end the one open
        for account in [2, 1] {
            assert_eq!(
                world
                    .sessions
                    .open(Uuid::from_u128(account), &mut world.rng, now, &mut out),
                Err(TooManySessions)
            );
        }
        assert!(out.is_empty());
        assert_eq!(world.sessions.totals().refused.paused, 2);
        // the one open goes on, and takes its friends
        assert_eq!(
            world.send(2000, Packet::data(guest, &[1]), 1),
            forward(HOST)
        );
        assert!(world.join(&code).is_ok());
        assert!(!world
            .send(HOST, Packet::control(host, PacketKind::Hello), 1)
            .is_empty());
    }

    #[test]
    fn new_limits_apply_to_the_sessions_open() {
        let mut world = World::new();
        let (host, guest) = world.hosted();
        let code = world
            .sessions
            .sessions
            .values()
            .next()
            .unwrap()
            .code
            .clone();
        let before = world.sessions.generation();
        let limits = Limits {
            max_guests: 2,
            rate_kib: 128,
            idle_secs: 30,
            ..world.sessions.limits()
        };
        world.sessions.set_limits(limits);
        assert!(world.sessions.generation() > before);
        assert!(world.join(&code).is_ok());
        assert_eq!(world.join(&code), Err(JoinError::SessionFull));
        // the burst is now 64 KiB
        let payload = [0u8; MAX_PAYLOAD_BYTES];
        let mut sent = 0;
        while !world
            .send(2000, Packet::data(guest, &payload), 1)
            .is_empty()
        {
            sent += 1;
        }
        assert_eq!(sent, 64 * 1024 / (HEADER + MAX_PAYLOAD_BYTES));
        // and a session ends after 30 s without its host
        world.send(HOST, Packet::control(host, PacketKind::Hello), 1);
        assert!(world.sessions.expire(world.at(30)).is_empty());
        assert!(!world.sessions.expire(world.at(31)).is_empty());
        assert!(world.sessions.is_empty());
    }

    #[test]
    fn the_generation_grows_with_what_the_admin_sees() {
        let mut world = World::new();
        let mut last = world.sessions.generation();
        let mut grew = |world: &World| {
            let now = world.sessions.generation();
            let grew = now > last;
            last = now;
            grew
        };
        let (_, guest) = world.hosted();
        assert!(grew(&world));
        world.send(2000, Packet::data(guest, &[1]), 1);
        assert!(grew(&world), "a friend came");
        world.send(2000, Packet::data(guest, &[1]), 2);
        assert!(!grew(&world), "a packet changes nothing");
        world.send(2000, Packet::control(guest, PacketKind::Close), 3);
        assert!(grew(&world), "a friend left");
        world.sessions.expire(world.at(200));
        assert!(grew(&world), "the session ended");
    }
}
