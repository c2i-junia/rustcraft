//! The state of the relay, in memory: its sessions, their tokens and where their peers are.
//! Everything here is pure: the UDP task (`server.rs`) and the routes (`routes.rs`) hand it the
//! datagrams, the time and the random source, and send what it answers.

use std::{
    collections::HashMap,
    net::SocketAddr,
    time::{Duration, Instant},
};

use rand::{Rng, RngCore};
use rustcraft_protocol::relay::{
    Packet, PacketKind, RelayToken, CODE_ALPHABET, CODE_LENGTH, IDLE_TIMEOUT_SECS, TOKEN_BYTES,
};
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
}

/// Why a session cannot be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooManySessions;

/// Why a code lets no one in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinError {
    UnknownCode,
    SessionFull,
}

/// A byte budget refilled at [`RATE_BYTES_PER_SEC`] up to [`BURST_BYTES`].
#[derive(Clone, Copy, Debug)]
pub struct TokenBucket {
    bytes: f64,
    at: Instant,
}

impl TokenBucket {
    pub fn full(now: Instant) -> Self {
        Self {
            bytes: BURST_BYTES,
            at: now,
        }
    }

    /// Spends `len` bytes at `now`, or nothing when the budget has not that much left.
    pub fn take(&mut self, len: usize, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.at).as_secs_f64();
        self.bytes = (self.bytes + elapsed * RATE_BYTES_PER_SEC).min(BURST_BYTES);
        self.at = self.at.max(now);
        let len = len as f64;
        if self.bytes < len {
            return false;
        }
        self.bytes -= len;
        true
    }
}

struct Guest {
    /// Where its packets come from: the source of the first one, for good.
    addr: Option<SocketAddr>,
    last_seen: Instant,
}

struct Session {
    code: String,
    host_token: RelayToken,
    /// Where the host is: the source of its last `Hello`.
    host: Option<SocketAddr>,
    last_hello: Instant,
    guests: HashMap<RelayToken, Guest>,
    bucket: TokenBucket,
}

impl Session {
    /// The `Close` of every peer whose address is known: the host and each guest.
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

fn control(to: SocketAddr, token: RelayToken, kind: PacketKind) -> Outgoing {
    Outgoing::Control { to, token, kind }
}

/// The sessions of the relay, one per account at most.
pub struct Sessions {
    max_sessions: usize,
    /// By the account that opened it.
    sessions: HashMap<Uuid, Session>,
    codes: HashMap<String, Uuid>,
    /// Every token, the host's and the guests', to the account of its session.
    tokens: HashMap<RelayToken, Uuid>,
}

impl Sessions {
    pub fn new(max_sessions: usize) -> Self {
        Self {
            max_sessions,
            sessions: HashMap::new(),
            codes: HashMap::new(),
            tokens: HashMap::new(),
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
        self.close(account, out);
        if self.sessions.len() >= self.max_sessions {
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
                last_hello: now,
                guests: HashMap::new(),
                bucket: TokenBucket::full(now),
            },
        );
        Ok((code, host_token))
    }

    /// A guest token for the session of `code` (as `relay::parse_code` gives it).
    pub fn join(
        &mut self,
        code: &str,
        rng: &mut impl RngCore,
        now: Instant,
    ) -> Result<RelayToken, JoinError> {
        let account = *self.codes.get(code).ok_or(JoinError::UnknownCode)?;
        if self.sessions[&account].guests.len() >= MAX_GUESTS {
            return Err(JoinError::SessionFull);
        }
        let token = self.new_token(rng);
        self.tokens.insert(token, account);
        let guest = Guest {
            addr: None,
            last_seen: now,
        };
        self.sessions
            .get_mut(&account)
            .unwrap()
            .guests
            .insert(token, guest);
        Ok(token)
    }

    /// Closes the session of `account`, if any: its tokens die, and its peers are told.
    pub fn close(&mut self, account: Uuid, out: &mut Vec<Outgoing>) {
        let Some(session) = self.sessions.remove(&account) else {
            return;
        };
        session.close_all(out);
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
                    self.close(account, &mut out);
                }
                // The host's data always names the guest it goes to.
                PacketKind::Close | PacketKind::Data => {}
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
                    }
                }
                PacketKind::Close => {
                    out.push(Outgoing::Forward { to });
                    session.guests.remove(&packet.token);
                    self.tokens.remove(&packet.token);
                }
                PacketKind::Hello => {}
            }
            return out;
        }
        // From the guest, whose address is the first one it sent from.
        match guest.addr {
            None => guest.addr = Some(from),
            Some(addr) if addr != from => return out,
            Some(_) => {}
        }
        guest.last_seen = now;
        match packet.kind {
            PacketKind::Data => {
                if let Some(to) = session.host {
                    if session.bucket.take(bytes.len(), now) {
                        out.push(Outgoing::Forward { to });
                    }
                }
            }
            PacketKind::Hello => out.push(control(from, packet.token, PacketKind::Hello)),
            PacketKind::Close => {
                if let Some(to) = session.host {
                    out.push(Outgoing::Forward { to });
                }
                session.guests.remove(&packet.token);
                self.tokens.remove(&packet.token);
            }
        }
        out
    }

    /// Closes the sessions whose host is silent, and forgets the silent guests, telling the
    /// host which.
    pub fn expire(&mut self, now: Instant) -> Vec<Outgoing> {
        let mut out = Vec::new();
        let silent: Vec<Uuid> = self
            .sessions
            .iter()
            .filter(|(_, s)| now.saturating_duration_since(s.last_hello) >= IDLE_TIMEOUT)
            .map(|(&account, _)| account)
            .collect();
        for account in silent {
            self.close(account, &mut out);
        }
        for session in self.sessions.values_mut() {
            let host = session.host;
            session.guests.retain(|&token, guest| {
                let alive = now.saturating_duration_since(guest.last_seen) < IDLE_TIMEOUT;
                if !alive {
                    self.tokens.remove(&token);
                    if let (Some(to), Some(_)) = (host, guest.addr) {
                        out.push(control(to, token, PacketKind::Close));
                    }
                }
                alive
            });
        }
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
            self.sessions.join(code, &mut self.rng, now)
        }

        fn send(&mut self, from: u16, packet: Packet, secs: u64) -> Vec<Outgoing> {
            let now = self.at(secs);
            self.sessions
                .route(addr(from), &packet.encode().unwrap(), now)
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
        world.sessions.close(Uuid::from_u128(1), &mut out);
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
}
