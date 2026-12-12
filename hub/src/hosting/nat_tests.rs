//! The punch of a pair through NATs, in memory: the relay's sessions, each side's punch
//! (`rustcraft_protocol::relay::punch`) and two NATs between them, on a clock of their own. A
//! NAT of the kind most boxes are (a cone) lets the pair go direct; a symmetric one (many 4G
//! carriers) does not, and the pair plays on through the relay.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::{Ipv4Addr, SocketAddr},
    time::{Duration, Instant},
};

use rand::rngs::OsRng;
use rustcraft_protocol::relay::{
    decode_peer, encode_candidates,
    punch::{Punch, Route, PUNCH_TIMEOUT},
    Candidates, Packet, PacketKind, RelayToken,
};
use uuid::Uuid;

use super::relay::{encode_outgoing, Outgoing, Sessions, MAX_SESSIONS};

const RELAY: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 24000);
const STEP: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, PartialEq, Eq)]
enum NatKind {
    /// One public port per inside socket, whatever it sends to; it lets in only what comes from
    /// where that socket sent (a port-restricted cone).
    Cone,
    /// One public port per inside socket and destination.
    Symmetric,
}

struct Nat {
    kind: NatKind,
    public: Ipv4Addr,
    /// The public port of each inside socket (and destination, when symmetric).
    ports: HashMap<(SocketAddr, Option<SocketAddr>), u16>,
    inside: HashMap<u16, SocketAddr>,
    /// The remote addresses each public port sent to: the only ones let in.
    open: HashSet<(u16, SocketAddr)>,
    next: u16,
}

impl Nat {
    fn new(kind: NatKind, public: Ipv4Addr) -> Self {
        Self {
            kind,
            public,
            ports: HashMap::new(),
            inside: HashMap::new(),
            open: HashSet::new(),
            next: 40000,
        }
    }

    /// The public address a datagram from `from` to `to` leaves with.
    fn out(&mut self, from: SocketAddr, to: SocketAddr) -> SocketAddr {
        let key = match self.kind {
            NatKind::Cone => (from, None),
            NatKind::Symmetric => (from, Some(to)),
        };
        let port = *self.ports.entry(key).or_insert_with(|| {
            self.next += 1;
            self.next
        });
        self.inside.insert(port, from);
        self.open.insert((port, to));
        SocketAddr::from((self.public, port))
    }

    /// The inside socket a datagram from `from` to the public port `port` goes to, if any.
    fn inward(&self, port: u16, from: SocketAddr) -> Option<SocketAddr> {
        self.open
            .contains(&(port, from))
            .then(|| self.inside[&port])
    }
}

/// One side of the pair, as its bridge acts.
struct Side {
    nat: Nat,
    socket: SocketAddr,
    /// The token it talks to the relay with: the host's own, or the guest's.
    token: RelayToken,
    punch: Option<Punch>,
    /// The game's payloads it received, and whether straight from the peer.
    received: Vec<(Vec<u8>, bool)>,
}

impl Side {
    fn route(&self) -> Route {
        self.punch.as_ref().map_or(Route::Relayed, Punch::route)
    }
}

struct World {
    sessions: Sessions,
    clock: Instant,
    host: Side,
    guest: Side,
    guest_token: RelayToken,
    /// The datagrams on the wire: from (public), to, bytes.
    wire: VecDeque<(SocketAddr, SocketAddr, Vec<u8>)>,
    /// The game's packets the relay forwarded.
    relayed: usize,
}

#[derive(Clone, Copy)]
enum Who {
    Host,
    Guest,
}

impl World {
    fn new(host: NatKind, guest: NatKind) -> Self {
        let mut sessions = Sessions::new(MAX_SESSIONS);
        let clock = Instant::now();
        let (code, host_token) = sessions
            .open(Uuid::from_u128(1), &mut OsRng, clock, &mut Vec::new())
            .unwrap();
        let guest_token = sessions
            .join(&code, Uuid::from_u128(2), &mut OsRng, clock)
            .unwrap();
        let side = |kind, public, socket: &str, token| Side {
            nat: Nat::new(kind, public),
            socket: socket.parse().unwrap(),
            token,
            punch: None,
            received: Vec::new(),
        };
        let mut world = Self {
            sessions,
            clock,
            host: side(
                host,
                Ipv4Addr::new(198, 51, 100, 1),
                "192.168.1.10:5000",
                host_token,
            ),
            guest: side(
                guest,
                Ipv4Addr::new(203, 0, 113, 9),
                "10.0.0.4:6000",
                guest_token,
            ),
            guest_token,
            wire: VecDeque::new(),
            relayed: 0,
        };
        // each bridge says hello and where it is on its network, the host first
        for who in [Who::Host, Who::Guest] {
            let side = world.side(who);
            let (token, local) = (side.token, side.socket);
            world.send(who, Packet::control(token, PacketKind::Hello), RELAY);
            let payload = encode_candidates(&Candidates::of([local]));
            world.send(
                who,
                Packet::with_payload(token, PacketKind::Candidates, &payload),
                RELAY,
            );
        }
        world.flush();
        world
    }

    fn side(&mut self, who: Who) -> &mut Side {
        match who {
            Who::Host => &mut self.host,
            Who::Guest => &mut self.guest,
        }
    }

    /// Sends from inside `who` to `to`, through its NAT.
    fn send(&mut self, who: Who, packet: Packet, to: SocketAddr) {
        let side = self.side(who);
        let from = side.nat.out(side.socket, to);
        self.wire.push_back((from, to, packet.encode().unwrap()));
    }

    /// Sends a payload of the game, straight when the side's path is direct.
    fn play(&mut self, who: Who, payload: &[u8]) {
        let to = self
            .side(who)
            .punch
            .as_ref()
            .and_then(Punch::direct)
            .unwrap_or(RELAY);
        let token = self.guest_token;
        self.send(who, Packet::data(token, payload), to);
        self.flush();
    }

    /// Carries the datagrams on the wire until none is left.
    fn flush(&mut self) {
        while let Some((from, to, bytes)) = self.wire.pop_front() {
            if to == RELAY {
                for outgoing in self.sessions.route(from, &bytes, self.clock) {
                    let sent = match outgoing {
                        Outgoing::Forward { to } => {
                            self.relayed += 1;
                            (to, bytes.clone())
                        }
                        other => (relay_to(&other), encode_outgoing(&other).unwrap()),
                    };
                    self.wire.push_back((RELAY, sent.0, sent.1));
                }
                continue;
            }
            let who = if to.ip() == self.host.nat.public {
                Who::Host
            } else if to.ip() == self.guest.nat.public {
                Who::Guest
            } else {
                continue; // nobody there
            };
            if self.side(who).nat.inward(to.port(), from).is_some() {
                self.receive(who, from, &bytes);
            }
        }
    }

    /// What `who`'s bridge does with a datagram from `from`.
    fn receive(&mut self, who: Who, from: SocketAddr, bytes: &[u8]) {
        let now = self.clock;
        let Some(packet) = Packet::decode(bytes) else {
            return;
        };
        let side = self.side(who);
        if from == RELAY {
            match packet.kind {
                PacketKind::Peer => {
                    let peer = decode_peer(packet.payload).unwrap();
                    if side.punch.as_ref().is_none_or(|p| p.id() != peer.punch) {
                        side.punch = Some(Punch::new(&peer, now));
                    }
                }
                PacketKind::Data => side.received.push((packet.payload.to_vec(), false)),
                _ => {}
            }
            return;
        }
        let Some(punch) = side.punch.as_mut() else {
            return;
        };
        let id = punch.id();
        let answer = match packet.kind {
            PacketKind::Punch | PacketKind::PunchAck if packet.token == id => {
                punch.receive(from, packet.kind, now)
            }
            PacketKind::Data if punch.accepts(from, now) => {
                side.received.push((packet.payload.to_vec(), true));
                None
            }
            _ => None,
        };
        if let Some(to) = answer {
            self.send(who, Packet::control(id, PacketKind::PunchAck), to);
        }
    }

    /// Lets `time` pass, the punches sending what they have to at each step.
    fn run(&mut self, time: Duration) {
        let end = self.clock + time;
        while self.clock < end {
            self.clock += STEP;
            let now = self.clock;
            for who in [Who::Host, Who::Guest] {
                let mut out = Vec::new();
                let Some(punch) = self.side(who).punch.as_mut() else {
                    continue;
                };
                punch.poll(now, &mut out);
                let id = punch.id();
                for (to, kind) in out {
                    self.send(who, Packet::control(id, kind), to);
                }
            }
            self.flush();
        }
    }
}

fn relay_to(outgoing: &Outgoing) -> SocketAddr {
    match *outgoing {
        Outgoing::Forward { to } | Outgoing::Control { to, .. } | Outgoing::Peer { to, .. } => to,
    }
}

#[test]
fn behind_two_cone_nats_the_pair_goes_direct_and_the_game_leaves_the_relay() {
    let mut world = World::new(NatKind::Cone, NatKind::Cone);
    assert_eq!(
        world.guest.route(),
        Route::Punching,
        "the relay paired them"
    );
    // the game does not wait for the punch
    world.play(Who::Guest, b"connect");
    assert_eq!(world.host.received, vec![(b"connect".to_vec(), false)]);

    world.run(PUNCH_TIMEOUT);
    assert_eq!(world.host.route(), Route::Direct);
    assert_eq!(world.guest.route(), Route::Direct);
    let relayed = world.relayed;
    world.play(Who::Guest, b"move");
    world.play(Who::Host, b"chunk");
    assert_eq!(world.host.received.last(), Some(&(b"move".to_vec(), true)));
    assert_eq!(
        world.guest.received.last(),
        Some(&(b"chunk".to_vec(), true))
    );
    assert_eq!(world.relayed, relayed, "nothing more crossed the relay");

    // the keepalives hold the path open long after the punch
    world.run(PUNCH_TIMEOUT * 5);
    assert_eq!(world.guest.route(), Route::Direct);
}

#[test]
fn behind_a_symmetric_nat_the_pair_plays_on_through_the_relay() {
    for (host, guest) in [
        (NatKind::Cone, NatKind::Symmetric),
        (NatKind::Symmetric, NatKind::Cone),
        (NatKind::Symmetric, NatKind::Symmetric),
    ] {
        let mut world = World::new(host, guest);
        world.run(PUNCH_TIMEOUT + STEP * 2);
        assert_eq!(world.host.route(), Route::Relayed);
        assert_eq!(world.guest.route(), Route::Relayed);
        world.play(Who::Guest, b"move");
        world.play(Who::Host, b"chunk");
        assert_eq!(world.host.received.last(), Some(&(b"move".to_vec(), false)));
        assert_eq!(
            world.guest.received.last(),
            Some(&(b"chunk".to_vec(), false))
        );
    }
}
