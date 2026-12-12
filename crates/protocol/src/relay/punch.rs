//! A direct path between the two bridges of a pair (the host's and one guest's), punched through
//! their NATs, with the relay kept as the way back. Pure: the bridges hand it what they receive
//! and the time, and send what it answers.
//!
//! How a pair goes direct:
//!
//! 1. Each bridge talks to the relay from one socket, the same that its punches and the game's
//!    packets leave from, so that the relay sees the address its NAT gives that socket. A
//!    bridge that can punch tells the relay where it is on its own network
//!    ([`PacketKind::Candidates`], with its token, from the address the relay knows it by).
//! 2. Once both sides of a pair did, the relay sends each a [`PacketKind::Peer`]: a punch id
//!    drawn for the pair, and where the other side may be reached: the address the relay sees
//!    it from, and its own network's addresses only when both are behind the same public
//!    address (a LAN). The relay does it for a guest it handed a token to (a friend the hub
//!    checked) and for its host, nobody else, and a few times at most.
//! 3. Both sides send a [`PacketKind::Punch`] of the id to each candidate every
//!    [`PROBE_EVERY`], which opens their NAT to the other side; a side answers each punch with a
//!    [`PacketKind::PunchAck`] to where it came from, and takes the address of the first answer
//!    it gets as the direct path. A cone NAT lets this through; a symmetric one (many 4G
//!    carriers) gives the punches another address than the relay saw, and nothing comes back.
//! 4. Once direct, the game's packets ([`PacketKind::Data`], the guest token as on the relay) go
//!    straight to the peer, and a `Punch` every [`KEEPALIVE_EVERY`] keeps both NATs open.
//!    Nothing heard on the path for [`DIRECT_TIMEOUT`] sends them back through the relay.
//! 5. A pair not direct after [`PUNCH_TIMEOUT`] stays on the relay. It never waited for it: the
//!    game connects through the relay at once and moves to the direct path once it works, which
//!    netcode does not notice (the bridges carry its packets as they are).
//!
//! Security: the punch id is the only secret on the wire between the peers, and lets nobody
//! into a session (a punch only opens a path); a bridge takes game packets from the relay, or
//! from an address that answered a punch of its pair. Punches are header-only and answered
//! one for one, never larger: nothing amplifies. The addresses never leave the bridges: the
//! game only learns whether a pair is direct ([`Route`]).

use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

use super::{PacketKind, PeerInfo, RelayToken, MAX_CANDIDATES};

/// How often a side sends its punches while punching.
pub const PROBE_EVERY: Duration = Duration::from_millis(150);
/// How long a pair punches before it gives up and stays on the relay.
pub const PUNCH_TIMEOUT: Duration = Duration::from_secs(4);
/// How often a side sends a `Punch` on a direct path, to keep the NATs open: far under the 30 s
/// many NATs forget a UDP mapping after.
pub const KEEPALIVE_EVERY: Duration = Duration::from_secs(1);
/// How long a direct path lives without a packet from the peer.
pub const DIRECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The addresses a pair punches at once: those of the relay, and those its punches came from.
pub const MAX_ADDRESSES: usize = MAX_CANDIDATES * 2;

/// The way the packets of a pair go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Through the relay, punching alongside.
    Punching,
    /// Straight to the peer.
    Direct,
    /// Through the relay, for good: the punch failed, or the direct path went silent.
    Relayed,
}

#[derive(Clone, Copy, Debug)]
enum State {
    Punching {
        since: Instant,
        last_probe: Option<Instant>,
    },
    Direct {
        to: SocketAddr,
        last_heard: Instant,
        last_keepalive: Instant,
    },
    Relayed,
}

/// The punch of a pair, on one side.
#[derive(Debug)]
pub struct Punch {
    id: RelayToken,
    /// Where the punches go.
    targets: Vec<SocketAddr>,
    /// The addresses a punch or an answer of this pair came from: where game packets are taken
    /// from.
    verified: Vec<SocketAddr>,
    state: State,
}

impl Punch {
    /// Starts punching to the peer the relay named.
    pub fn new(peer: &PeerInfo, now: Instant) -> Self {
        Self {
            id: peer.punch,
            targets: peer.candidates.iter().collect(),
            verified: Vec::new(),
            state: State::Punching {
                since: now,
                last_probe: None,
            },
        }
    }

    /// The punch id of the pair.
    pub fn id(&self) -> RelayToken {
        self.id
    }

    pub fn route(&self) -> Route {
        match self.state {
            State::Punching { .. } => Route::Punching,
            State::Direct { .. } => Route::Direct,
            State::Relayed => Route::Relayed,
        }
    }

    /// Where the game's packets go when the path is direct.
    pub fn direct(&self) -> Option<SocketAddr> {
        match self.state {
            State::Direct { to, .. } => Some(to),
            _ => None,
        }
    }

    /// What to send at `now`, each a `kind` of [`Punch::id`] to an address: the probes while
    /// punching, the keepalive once direct. Gives up a punch that took too long, and a direct
    /// path gone silent.
    pub fn poll(&mut self, now: Instant, out: &mut Vec<(SocketAddr, PacketKind)>) {
        match &mut self.state {
            State::Punching { since, last_probe } => {
                if now.saturating_duration_since(*since) >= PUNCH_TIMEOUT {
                    self.state = State::Relayed;
                    return;
                }
                let due = last_probe
                    .is_none_or(|last| now.saturating_duration_since(last) >= PROBE_EVERY);
                if due {
                    *last_probe = Some(now);
                    out.extend(self.targets.iter().map(|&to| (to, PacketKind::Punch)));
                }
            }
            State::Direct {
                to,
                last_heard,
                last_keepalive,
            } => {
                if now.saturating_duration_since(*last_heard) >= DIRECT_TIMEOUT {
                    self.state = State::Relayed;
                    return;
                }
                if now.saturating_duration_since(*last_keepalive) >= KEEPALIVE_EVERY {
                    *last_keepalive = now;
                    out.push((*to, PacketKind::Punch));
                }
            }
            State::Relayed => {}
        }
    }

    /// A `Punch` or a `PunchAck` of [`Punch::id`] came from `from`: where to answer, for a
    /// punch. The first answer makes the path direct.
    pub fn receive(
        &mut self,
        from: SocketAddr,
        kind: PacketKind,
        now: Instant,
    ) -> Option<SocketAddr> {
        if matches!(self.state, State::Relayed) {
            return None;
        }
        self.verify(from);
        match kind {
            PacketKind::Punch => {
                // where the peer's NAT sends from, when it is not where the relay saw it
                if !self.targets.contains(&from) && self.targets.len() < MAX_ADDRESSES {
                    self.targets.push(from);
                }
                self.heard(from, now);
                Some(from)
            }
            PacketKind::PunchAck => {
                self.go_direct(from, now);
                self.heard(from, now);
                None
            }
            _ => None,
        }
    }

    /// Whether a game packet of the pair that came from `from` is taken: from an address that
    /// answered a punch. One makes the path direct while punching: the peer went direct first.
    pub fn accepts(&mut self, from: SocketAddr, now: Instant) -> bool {
        if !self.verified.contains(&from) {
            return false;
        }
        if matches!(self.state, State::Punching { .. }) {
            self.go_direct(from, now);
        }
        self.heard(from, now);
        true
    }

    fn verify(&mut self, from: SocketAddr) {
        if !self.verified.contains(&from) && self.verified.len() < MAX_ADDRESSES {
            self.verified.push(from);
        }
    }

    fn go_direct(&mut self, to: SocketAddr, now: Instant) {
        if matches!(self.state, State::Punching { .. }) {
            self.state = State::Direct {
                to,
                last_heard: now,
                last_keepalive: now,
            };
        }
    }

    /// The peer is alive on the direct path.
    fn heard(&mut self, from: SocketAddr, now: Instant) {
        if let State::Direct { to, last_heard, .. } = &mut self.state {
            if *to == from {
                *last_heard = now;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relay::Candidates;

    fn address(text: &str) -> SocketAddr {
        text.parse().unwrap()
    }

    fn punch(candidates: &[&str], now: Instant) -> Punch {
        Punch::new(
            &PeerInfo {
                punch: RelayToken([7; 16]),
                candidates: Candidates::of(candidates.iter().map(|c| address(c))),
                account: None,
            },
            now,
        )
    }

    fn polled(punch: &mut Punch, now: Instant) -> Vec<(SocketAddr, PacketKind)> {
        let mut out = Vec::new();
        punch.poll(now, &mut out);
        out
    }

    #[test]
    fn a_punch_probes_every_candidate_until_one_answers() {
        let start = Instant::now();
        let mut punch = punch(&["198.51.100.1:4000", "192.168.1.2:4000"], start);
        assert_eq!(punch.route(), Route::Punching);
        assert_eq!(polled(&mut punch, start).len(), 2);
        assert!(
            polled(&mut punch, start).is_empty(),
            "not before the next probe is due"
        );
        assert_eq!(polled(&mut punch, start + PROBE_EVERY).len(), 2);

        let peer = address("198.51.100.1:4000");
        assert_eq!(punch.receive(peer, PacketKind::PunchAck, start), None);
        assert_eq!(punch.route(), Route::Direct);
        assert_eq!(punch.direct(), Some(peer));
    }

    #[test]
    fn a_punch_is_answered_where_it_came_from_and_that_address_is_punched_too() {
        let start = Instant::now();
        let mut punch = punch(&["198.51.100.1:4000"], start);
        // a NAT that gave the peer's punches another port than the relay saw
        let other = address("198.51.100.1:4321");
        assert_eq!(punch.receive(other, PacketKind::Punch, start), Some(other));
        let targets: Vec<_> = polled(&mut punch, start)
            .into_iter()
            .map(|(to, _)| to)
            .collect();
        assert!(targets.contains(&other));
        assert_eq!(
            punch.route(),
            Route::Punching,
            "a punch alone proves one way only"
        );
    }

    #[test]
    fn game_packets_are_taken_only_from_an_address_that_punched() {
        let start = Instant::now();
        let mut punch = punch(&["198.51.100.1:4000"], start);
        let peer = address("198.51.100.1:4000");
        assert!(!punch.accepts(peer, start), "nothing proved it is the peer");
        punch.receive(peer, PacketKind::Punch, start);
        assert!(punch.accepts(peer, start));
        assert_eq!(punch.direct(), Some(peer), "the peer went direct first");
        assert!(!punch.accepts(address("203.0.113.9:4000"), start));
    }

    #[test]
    fn a_punch_that_nobody_answers_stays_on_the_relay() {
        let start = Instant::now();
        let mut punch = punch(&["198.51.100.1:4000"], start);
        let mut now = start;
        while now < start + PUNCH_TIMEOUT {
            polled(&mut punch, now);
            now += PROBE_EVERY;
        }
        assert!(polled(&mut punch, now).is_empty());
        assert_eq!(punch.route(), Route::Relayed);
        let late = address("198.51.100.1:4000");
        assert_eq!(punch.receive(late, PacketKind::PunchAck, now), None);
        assert_eq!(
            punch.route(),
            Route::Relayed,
            "a late answer does not reopen it"
        );
    }

    #[test]
    fn a_direct_path_is_kept_alive_and_given_up_once_silent() {
        let start = Instant::now();
        let mut punch = punch(&["198.51.100.1:4000"], start);
        let peer = address("198.51.100.1:4000");
        punch.receive(peer, PacketKind::PunchAck, start);
        assert!(polled(&mut punch, start).is_empty());
        let later = start + KEEPALIVE_EVERY;
        assert_eq!(polled(&mut punch, later), vec![(peer, PacketKind::Punch)]);
        // the peer answers: the path lives on past the timeout from the start
        punch.receive(peer, PacketKind::PunchAck, later);
        polled(&mut punch, start + DIRECT_TIMEOUT);
        assert_eq!(punch.route(), Route::Direct);
        polled(&mut punch, later + DIRECT_TIMEOUT);
        assert_eq!(punch.route(), Route::Relayed);
        assert_eq!(punch.direct(), None);
    }

    #[test]
    fn a_pair_punches_a_bounded_number_of_addresses() {
        let start = Instant::now();
        let mut punch = punch(&["198.51.100.1:4000"], start);
        for port in 0..100 {
            punch.receive(
                address(&format!("198.51.100.1:{}", 5000 + port)),
                PacketKind::Punch,
                start,
            );
        }
        assert!(polled(&mut punch, start).len() <= MAX_ADDRESSES);
    }
}
