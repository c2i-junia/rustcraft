//! The bridges between the game and the relay, in std alone: blocking sockets with a read
//! timeout, a thread per socket.
//!
//! - [`HostBridge`], in the host's game: one socket to the network, and per guest a socket on
//!   127.0.0.1 connected to the integrated server, so that the server sees each guest as an
//!   address of its own. The packets of a guest are sorted by their guest token, and what the
//!   server answers on a guest's socket goes back with that token.
//! - [`GuestBridge`], in a guest's game: a socket on 127.0.0.1 that the client's netcode
//!   connects to as to a server, and one socket to the network, never changed (the relay knows a
//!   guest by the address of its first packet). The header goes on the way out and comes off the
//!   way in.
//!
//! Each bridge's socket to the network talks to the relay and, once a direct path is punched
//! (`super::punch`), straight to the peer: the same socket, so that the address the relay sees
//! is the one its NAT opens to the peer. The game's packets go direct while the path lives and
//! through the relay otherwise, which the netcode on either side never sees. A bridge takes
//! packets from the relay, and from an address that answered a punch of its pair, nothing else.
//!
//! Both say [`PacketKind::Hello`] at once, then every [`HELLO_INTERVAL_SECS`], and tell the
//! relay [`PacketKind::Close`] when stopped. Starting one resolves the relay's host, which may
//! block: call it off the frame.

use std::{
    collections::HashMap,
    io,
    net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use super::punch::{Punch, Route};
use super::{
    decode_peer, encode_candidates, Candidates, Packet, PacketKind, RelayToken,
    HELLO_INTERVAL_SECS, MAX_PACKET_BYTES,
};

/// How long a blocked read waits before the thread looks whether it must stop: the longest a
/// stopped bridge keeps its threads.
const READ_TIMEOUT: Duration = Duration::from_millis(250);
/// How long a read of the network socket waits: the punches go out at least as often.
const NETWORK_READ_TIMEOUT: Duration = Duration::from_millis(50);
/// The guests a host bridge serves at once: the relay's limit.
pub const MAX_GUESTS: usize = 4;
/// How often a guest's bridge says it can punch until the relay pairs it, and how many times.
const CANDIDATES_EVERY: Duration = Duration::from_secs(1);
const CANDIDATES_TRIES: u32 = 5;

/// What a bridge does besides the relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BridgeOptions {
    /// Whether it punches direct paths: a bridge that does not stays on the relay, as one of
    /// before did.
    pub punch: bool,
}

impl Default for BridgeOptions {
    fn default() -> Self {
        Self { punch: true }
    }
}

/// Why a bridge ended by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeEnd {
    /// The relay closed the session: the host closed it, or it timed out.
    Closed,
    /// A socket failed.
    Failed(String),
}

/// The relay's `host:port` as an IPv4 address: the hub's relay, as its worlds, is IPv4 only.
pub fn resolve_ipv4(relay: &str) -> io::Result<SocketAddr> {
    relay
        .to_socket_addrs()?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{relay} has no IPv4 address"),
            )
        })
}

/// What the threads of a bridge share.
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// The relay answered a `Hello`: the token works.
    reached: AtomicBool,
    end: Mutex<Option<BridgeEnd>>,
}

impl Shared {
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn end(&self, end: BridgeEnd) {
        self.end.lock().unwrap().get_or_insert(end);
        self.stop.store(true, Ordering::Release);
    }
}

/// The socket of a bridge to the network: bound on every IPv4 address, not connected, as it
/// talks to the relay and to the peers it punches to.
struct Network {
    socket: UdpSocket,
    relay: SocketAddr,
}

impl Network {
    fn open(relay: SocketAddr) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_read_timeout(Some(NETWORK_READ_TIMEOUT))?;
        Ok(Self { socket, relay })
    }

    fn send(&self, packet: Packet, to: SocketAddr) {
        let mut out = [0u8; MAX_PACKET_BYTES];
        if let Some(len) = packet.encode_into(&mut out) {
            let _ = self.socket.send_to(&out[..len], to);
        }
    }

    fn send_control(&self, token: RelayToken, kind: PacketKind) {
        self.send(Packet::control(token, kind), self.relay);
    }

    /// Tells the relay where this socket is on its own network, with `token`.
    fn send_candidates(&self, token: RelayToken) {
        let payload = encode_candidates(&self.local_candidates());
        self.send(
            Packet::with_payload(token, PacketKind::Candidates, &payload),
            self.relay,
        );
    }

    /// Where this socket is on its own network: the address of the interface the relay is
    /// reached through (a socket connected, which sends nothing, tells it), at its port.
    fn local_candidates(&self) -> Candidates {
        let port = self.socket.local_addr().map_or(0, |address| address.port());
        let interface = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .and_then(|probe| {
                probe.connect(self.relay)?;
                probe.local_addr()
            })
            .map(|address| SocketAddr::new(address.ip(), port));
        Candidates::of(interface.ok())
    }

    /// Sends what the punch of a pair has to send now.
    fn poll(&self, punch: &mut Punch, now: Instant) {
        let mut out = Vec::new();
        punch.poll(now, &mut out);
        for (to, kind) in out {
            self.send(Packet::control(punch.id(), kind), to);
        }
    }

    /// A punch or its answer, from a peer: answers it.
    fn punched(&self, punch: &mut Punch, from: SocketAddr, kind: PacketKind) {
        if let Some(to) = punch.receive(from, kind, Instant::now()) {
            self.send(Packet::control(punch.id(), PacketKind::PunchAck), to);
        }
    }
}

/// Whether a failed read only means that nothing came: a timeout, or the ICMP error of an
/// earlier send, which some systems report on the next read.
fn is_transient(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock
            | io::ErrorKind::TimedOut
            | io::ErrorKind::Interrupted
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ConnectionReset
    )
}

/// Sends the `Hello` of `token` when it is due.
struct Hellos {
    token: RelayToken,
    last: Option<Instant>,
}

impl Hellos {
    /// Whether it sent one.
    fn tick(&mut self, network: &Network) -> bool {
        let due = self
            .last
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(HELLO_INTERVAL_SECS));
        if due {
            network.send_control(self.token, PacketKind::Hello);
            self.last = Some(Instant::now());
        }
        due
    }
}

/// The pair of a host with one of its guests.
struct Path {
    punch: Punch,
    /// The guest's account, as the relay named it.
    account: Option<uuid::Uuid>,
}

/// The punches of a host's pairs, by guest token.
type Paths = Mutex<HashMap<RelayToken, Path>>;

/// A guest of a host's bridge as the game shows it: its account when the relay named it, and
/// how its packets go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuestLinkState {
    pub account: Option<uuid::Uuid>,
    pub route: Route,
}

/// The host's bridge: between the network and the integrated server at `server`.
pub struct HostBridge {
    shared: Arc<Shared>,
    network: Arc<Network>,
    token: RelayToken,
    guests: Arc<Mutex<HashMap<RelayToken, Guest>>>,
    paths: Arc<Paths>,
    thread: Option<JoinHandle<()>>,
}

/// A guest of the host's bridge: its socket to the server, and the thread that reads it.
struct Guest {
    alive: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl HostBridge {
    /// Opens the bridge of the session of `host_token` at `relay` (`host:port`) to the server at
    /// `server`, punching direct paths to its guests.
    pub fn start(relay: &str, host_token: RelayToken, server: SocketAddr) -> io::Result<Self> {
        Self::start_with(relay, host_token, server, BridgeOptions::default())
    }

    pub fn start_with(
        relay: &str,
        host_token: RelayToken,
        server: SocketAddr,
        options: BridgeOptions,
    ) -> io::Result<Self> {
        let network = Arc::new(Network::open(resolve_ipv4(relay)?)?);
        let shared = Arc::new(Shared::default());
        let guests = Arc::new(Mutex::new(HashMap::new()));
        let paths = Arc::new(Paths::default());
        let thread = {
            let host = HostLoop {
                network: network.clone(),
                token: host_token,
                server,
                options,
                shared: shared.clone(),
                guests: guests.clone(),
                paths: paths.clone(),
            };
            thread::Builder::new()
                .name("relay-host".into())
                .spawn(move || host.run())?
        };
        Ok(Self {
            shared,
            network,
            token: host_token,
            guests,
            paths,
            thread: Some(thread),
        })
    }

    /// Whether the relay answered: the session is live.
    pub fn reached(&self) -> bool {
        self.shared.reached.load(Ordering::Acquire)
    }

    /// The guests served now.
    pub fn guests(&self) -> usize {
        self.guests.lock().unwrap().len()
    }

    /// Of the guests served now, how many are reached straight, without the relay.
    pub fn direct_guests(&self) -> usize {
        self.links()
            .iter()
            .filter(|link| link.route == Route::Direct)
            .count()
    }

    /// The guests served now: who, when the relay said, and how each is reached.
    pub fn links(&self) -> Vec<GuestLinkState> {
        let guests = self.guests.lock().unwrap();
        let paths = self.paths.lock().unwrap();
        guests
            .iter()
            .filter(|(_, guest)| !guest.thread.is_finished())
            .map(|(token, _)| match paths.get(token) {
                Some(path) => GuestLinkState {
                    account: path.account,
                    route: path.punch.route(),
                },
                None => GuestLinkState {
                    account: None,
                    route: Route::Relayed,
                },
            })
            .collect()
    }

    /// Why the bridge ended by itself, once it did.
    pub fn ended(&self) -> Option<BridgeEnd> {
        self.shared.end.lock().unwrap().clone()
    }

    /// Tells the relay the session is over and the threads to end, without waiting for them:
    /// they do within [`READ_TIMEOUT`].
    pub fn stop(&self) {
        if !self.shared.stop.swap(true, Ordering::AcqRel) {
            self.network.send_control(self.token, PacketKind::Close);
        }
    }

    /// Stops the bridge and waits for its threads.
    pub fn join(mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for HostBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The thread of a host's bridge that reads the network.
struct HostLoop {
    network: Arc<Network>,
    token: RelayToken,
    server: SocketAddr,
    options: BridgeOptions,
    shared: Arc<Shared>,
    guests: Arc<Mutex<HashMap<RelayToken, Guest>>>,
    paths: Arc<Paths>,
}

impl HostLoop {
    fn run(self) {
        let mut hellos = Hellos {
            token: self.token,
            last: None,
        };
        let mut buffer = [0u8; MAX_PACKET_BYTES + 1];
        // The sockets to the server, by guest token; the threads that read them hold clones.
        let mut sockets: HashMap<RelayToken, Arc<UdpSocket>> = HashMap::new();
        while !self.shared.stopping() {
            // with each Hello, in case the relay forgot: it pairs each guest a few times at most
            if hellos.tick(&self.network) && self.options.punch {
                self.network.send_candidates(self.token);
            }
            let now = Instant::now();
            for path in self.paths.lock().unwrap().values_mut() {
                self.network.poll(&mut path.punch, now);
            }
            let (len, from) = match self.network.socket.recv_from(&mut buffer) {
                Ok(received) => received,
                Err(error) if is_transient(&error) => continue,
                Err(error) => {
                    self.shared.end(BridgeEnd::Failed(error.to_string()));
                    break;
                }
            };
            let Some(packet) = Packet::decode(&buffer[..len]) else {
                continue;
            };
            let deliver = if from == self.network.relay {
                self.handle_relay(&packet, &mut sockets)
            } else {
                self.handle_peer(&packet, from)
            };
            if !deliver {
                continue;
            }
            let socket = match sockets.get(&packet.token) {
                Some(socket) => socket.clone(),
                None => match self.new_guest(packet.token) {
                    Ok(Some(socket)) => {
                        sockets.insert(packet.token, socket.clone());
                        socket
                    }
                    Ok(None) => continue,
                    Err(error) => {
                        self.shared.end(BridgeEnd::Failed(error.to_string()));
                        break;
                    }
                },
            };
            let _ = socket.send(packet.payload);
        }
        // the guests' threads end with the bridge
        for (_, guest) in self.guests.lock().unwrap().drain() {
            guest.alive.store(false, Ordering::Release);
            let _ = guest.thread.join();
        }
    }

    /// Handles a packet of the relay: whether it is a guest's data for the server.
    fn handle_relay(
        &self,
        packet: &Packet,
        sockets: &mut HashMap<RelayToken, Arc<UdpSocket>>,
    ) -> bool {
        match (packet.token == self.token, packet.kind) {
            (true, PacketKind::Hello) => self.shared.reached.store(true, Ordering::Release),
            (true, PacketKind::Close) => self.shared.end(BridgeEnd::Closed),
            (false, PacketKind::Close) => {
                sockets.remove(&packet.token);
                self.paths.lock().unwrap().remove(&packet.token);
                if let Some(guest) = self.guests.lock().unwrap().remove(&packet.token) {
                    guest.alive.store(false, Ordering::Release);
                }
            }
            (false, PacketKind::Peer) if self.options.punch => {
                let Some(peer) = decode_peer(packet.payload) else {
                    return false;
                };
                let mut paths = self.paths.lock().unwrap();
                // the relay repeats itself: a pair punching goes on as it was
                let known = paths
                    .get(&packet.token)
                    .is_some_and(|p| p.punch.id() == peer.punch);
                if !known && (paths.contains_key(&packet.token) || paths.len() < MAX_GUESTS * 2) {
                    let path = Path {
                        punch: Punch::new(&peer, Instant::now()),
                        account: peer.account,
                    };
                    paths.insert(packet.token, path);
                }
            }
            (false, PacketKind::Data) => return true,
            _ => {}
        }
        false
    }

    /// Handles a packet straight from a peer: whether it is a guest's data for the server.
    fn handle_peer(&self, packet: &Packet, from: SocketAddr) -> bool {
        let mut paths = self.paths.lock().unwrap();
        match packet.kind {
            PacketKind::Punch | PacketKind::PunchAck => {
                if let Some(path) = paths.values_mut().find(|p| p.punch.id() == packet.token) {
                    self.network.punched(&mut path.punch, from, packet.kind);
                }
                false
            }
            PacketKind::Data => paths
                .get_mut(&packet.token)
                .is_some_and(|path| path.punch.accepts(from, Instant::now())),
            _ => false,
        }
    }

    /// Opens the socket of a new guest to the server and its thread, unless the bridge has
    /// [`MAX_GUESTS`] already. What the server answers goes to the guest straight when its path
    /// is direct, through the relay otherwise.
    fn new_guest(&self, token: RelayToken) -> io::Result<Option<Arc<UdpSocket>>> {
        let mut guests = self.guests.lock().unwrap();
        // the threads of guests the relay closed are done: free them
        guests.retain(|_, guest| !guest.thread.is_finished());
        if guests.len() >= MAX_GUESTS {
            return Ok(None);
        }
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        socket.connect(self.server)?;
        socket.set_read_timeout(Some(READ_TIMEOUT))?;
        let socket = Arc::new(socket);
        let alive = Arc::new(AtomicBool::new(true));
        let thread = {
            let (socket, network, shared, alive, paths) = (
                socket.clone(),
                self.network.clone(),
                self.shared.clone(),
                alive.clone(),
                self.paths.clone(),
            );
            thread::Builder::new()
                .name("relay-guest".into())
                .spawn(move || {
                    let mut buffer = [0u8; MAX_PACKET_BYTES + 1];
                    while alive.load(Ordering::Acquire) && !shared.stopping() {
                        let len = match socket.recv(&mut buffer) {
                            Ok(len) => len,
                            Err(error) if is_transient(&error) => continue,
                            Err(_) => break,
                        };
                        let to = paths
                            .lock()
                            .unwrap()
                            .get(&token)
                            .and_then(|path| path.punch.direct())
                            .unwrap_or(network.relay);
                        network.send(Packet::data(token, &buffer[..len]), to);
                    }
                })?
        };
        guests.insert(token, Guest { alive, thread });
        Ok(Some(socket))
    }
}

/// A guest's bridge: the client's netcode connects to [`GuestBridge::local_addr`].
pub struct GuestBridge {
    shared: Arc<Shared>,
    network: Arc<Network>,
    token: RelayToken,
    local_addr: SocketAddr,
    punch: Arc<Mutex<Option<Punch>>>,
    threads: Vec<JoinHandle<()>>,
}

impl GuestBridge {
    /// Opens the bridge of the guest token `guest_token` at `relay` (`host:port`), punching a
    /// direct path to the host.
    pub fn start(relay: &str, guest_token: RelayToken) -> io::Result<Self> {
        Self::start_with(relay, guest_token, BridgeOptions::default())
    }

    pub fn start_with(
        relay: &str,
        guest_token: RelayToken,
        options: BridgeOptions,
    ) -> io::Result<Self> {
        let network = Arc::new(Network::open(resolve_ipv4(relay)?)?);
        let local = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        local.set_read_timeout(Some(READ_TIMEOUT))?;
        let local = Arc::new(local);
        let local_addr = local.local_addr()?;
        let shared = Arc::new(Shared::default());
        let punch: Arc<Mutex<Option<Punch>>> = Arc::default();
        // where the client is: the source of its last packet
        let client: Arc<Mutex<Option<SocketAddr>>> = Arc::default();
        let outward = {
            let (local, network, shared, client, punch) = (
                local.clone(),
                network.clone(),
                shared.clone(),
                client.clone(),
                punch.clone(),
            );
            thread::Builder::new()
                .name("relay-out".into())
                .spawn(move || {
                    let mut buffer = [0u8; MAX_PACKET_BYTES + 1];
                    while !shared.stopping() {
                        let (len, from) = match local.recv_from(&mut buffer) {
                            Ok(received) => received,
                            Err(error) if is_transient(&error) => continue,
                            Err(error) => {
                                shared.end(BridgeEnd::Failed(error.to_string()));
                                break;
                            }
                        };
                        *client.lock().unwrap() = Some(from);
                        let to = punch
                            .lock()
                            .unwrap()
                            .as_ref()
                            .and_then(Punch::direct)
                            .unwrap_or(network.relay);
                        network.send(Packet::data(guest_token, &buffer[..len]), to);
                    }
                })?
        };
        let inward = {
            let guest = GuestLoop {
                network: network.clone(),
                token: guest_token,
                options,
                shared: shared.clone(),
                punch: punch.clone(),
                local,
                client,
            };
            thread::Builder::new()
                .name("relay-in".into())
                .spawn(move || guest.run())?
        };
        Ok(Self {
            shared,
            network,
            token: guest_token,
            local_addr,
            punch,
            threads: vec![outward, inward],
        })
    }

    /// The address the client connects to, on 127.0.0.1.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Whether the relay answered: the token works.
    pub fn reached(&self) -> bool {
        self.shared.reached.load(Ordering::Acquire)
    }

    /// How the game's packets go now: [`Route::Relayed`] until the relay pairs the bridge with
    /// the host, and for good when it never does (a relay or a host of before).
    pub fn route(&self) -> Route {
        self.punch
            .lock()
            .unwrap()
            .as_ref()
            .map_or(Route::Relayed, Punch::route)
    }

    /// Why the bridge ended by itself, once it did.
    pub fn ended(&self) -> Option<BridgeEnd> {
        self.shared.end.lock().unwrap().clone()
    }

    /// Tells the relay this guest leaves and the threads to end, without waiting for them.
    pub fn stop(&self) {
        if !self.shared.stop.swap(true, Ordering::AcqRel) {
            self.network.send_control(self.token, PacketKind::Close);
        }
    }

    /// Stops the bridge and waits for its threads.
    pub fn join(mut self) {
        self.stop();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

impl Drop for GuestBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The thread of a guest's bridge that reads the network.
struct GuestLoop {
    network: Arc<Network>,
    token: RelayToken,
    options: BridgeOptions,
    shared: Arc<Shared>,
    punch: Arc<Mutex<Option<Punch>>>,
    local: Arc<UdpSocket>,
    client: Arc<Mutex<Option<SocketAddr>>>,
}

impl GuestLoop {
    fn run(self) {
        let mut hellos = Hellos {
            token: self.token,
            last: None,
        };
        let mut candidates: (u32, Option<Instant>) = (0, None);
        let mut buffer = [0u8; MAX_PACKET_BYTES + 1];
        while !self.shared.stopping() {
            hellos.tick(&self.network);
            let now = Instant::now();
            {
                let mut punch = self.punch.lock().unwrap();
                match punch.as_mut() {
                    Some(punch) => self.network.poll(punch, now),
                    None => {
                        let due = candidates
                            .1
                            .is_none_or(|last| now.duration_since(last) >= CANDIDATES_EVERY);
                        if self.options.punch && due && candidates.0 < CANDIDATES_TRIES {
                            self.network.send_candidates(self.token);
                            candidates = (candidates.0 + 1, Some(now));
                        }
                    }
                }
            }
            let (len, from) = match self.network.socket.recv_from(&mut buffer) {
                Ok(received) => received,
                Err(error) if is_transient(&error) => continue,
                Err(error) => {
                    self.shared.end(BridgeEnd::Failed(error.to_string()));
                    break;
                }
            };
            let Some(packet) = Packet::decode(&buffer[..len]) else {
                continue;
            };
            let mut punch = self.punch.lock().unwrap();
            let deliver = if from == self.network.relay {
                if packet.token != self.token {
                    continue;
                }
                match packet.kind {
                    PacketKind::Hello => self.shared.reached.store(true, Ordering::Release),
                    PacketKind::Close => self.shared.end(BridgeEnd::Closed),
                    PacketKind::Peer if self.options.punch => {
                        if let Some(peer) = decode_peer(packet.payload) {
                            if punch.as_ref().is_none_or(|p| p.id() != peer.punch) {
                                *punch = Some(Punch::new(&peer, Instant::now()));
                            }
                        }
                    }
                    _ => {}
                }
                packet.kind == PacketKind::Data
            } else {
                let Some(path) = punch.as_mut() else {
                    continue;
                };
                match packet.kind {
                    PacketKind::Punch | PacketKind::PunchAck if packet.token == path.id() => {
                        self.network.punched(path, from, packet.kind);
                        false
                    }
                    PacketKind::Data if packet.token == self.token => {
                        path.accepts(from, Instant::now())
                    }
                    _ => false,
                }
            };
            drop(punch);
            if deliver {
                let client = *self.client.lock().unwrap();
                if let Some(client) = client {
                    let _ = self.local.send_to(packet.payload, client);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relay::Candidates;

    const WAIT: Duration = Duration::from_secs(5);

    /// A socket on 127.0.0.1 that a test drives: the relay, the server or the client.
    fn socket() -> UdpSocket {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_read_timeout(Some(WAIT)).unwrap();
        socket
    }

    /// The next datagram, past the `Candidates` a bridge sends the relay alongside.
    fn recv(socket: &UdpSocket) -> (Vec<u8>, SocketAddr) {
        let mut buffer = [0u8; 2048];
        loop {
            let (len, from) = socket.recv_from(&mut buffer).expect("a datagram");
            let candidates = Packet::decode(&buffer[..len])
                .is_some_and(|packet| packet.kind == PacketKind::Candidates);
            if !candidates {
                return (buffer[..len].to_vec(), from);
            }
        }
    }

    /// The next packet of `kind`, and where it came from.
    fn recv_kind(socket: &UdpSocket, kind: PacketKind) -> (Vec<u8>, SocketAddr) {
        let mut buffer = [0u8; 2048];
        loop {
            let (len, from) = socket.recv_from(&mut buffer).expect("a datagram");
            if Packet::decode(&buffer[..len]).is_some_and(|packet| packet.kind == kind) {
                return (buffer[..len].to_vec(), from);
            }
        }
    }

    /// Sends `to` the `Peer` of the pair of `guest`, the other side at `at`.
    fn pair(
        relay: &UdpSocket,
        guest: RelayToken,
        punch: RelayToken,
        at: SocketAddr,
        to: SocketAddr,
    ) {
        let payload = super::super::encode_peer(&super::super::PeerInfo {
            punch,
            candidates: Candidates::of([at]),
            account: Some(uuid::Uuid::from_u128(9)),
        });
        send(
            relay,
            Packet::with_payload(guest, PacketKind::Peer, &payload),
            to,
        );
    }

    /// A packet of `bytes` as it was decoded.
    fn decoded(bytes: &[u8]) -> Packet<'_> {
        Packet::decode(bytes).expect("a relay packet")
    }

    fn token(byte: u8) -> RelayToken {
        RelayToken([byte; 16])
    }

    fn send(socket: &UdpSocket, packet: Packet, to: SocketAddr) {
        socket.send_to(&packet.encode().unwrap(), to).unwrap();
    }

    /// Waits until `done`, or fails after [`WAIT`].
    fn eventually(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < WAIT, "never: {what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn the_host_bridge_gives_each_guest_a_socket_to_the_server() {
        let (relay, server) = (socket(), socket());
        let host = token(1);
        let bridge = HostBridge::start(
            &relay.local_addr().unwrap().to_string(),
            host,
            server.local_addr().unwrap(),
        )
        .unwrap();
        let (hello, at) = recv(&relay);
        assert_eq!(
            hello,
            Packet::control(host, PacketKind::Hello).encode().unwrap()
        );
        assert!(!bridge.reached());
        send(&relay, Packet::control(host, PacketKind::Hello), at);
        eventually("the relay is reached", || bridge.reached());

        let (alex, sam) = (token(2), token(3));
        send(&relay, Packet::data(alex, b"from alex"), at);
        let (bytes, alex_at) = recv(&server);
        assert_eq!(bytes, b"from alex");
        assert!(alex_at.ip().is_loopback());
        send(&relay, Packet::data(sam, b"from sam"), at);
        let (bytes, sam_at) = recv(&server);
        assert_eq!(bytes, b"from sam");
        assert_ne!(alex_at, sam_at, "a socket per guest");
        send(&relay, Packet::data(alex, b"again"), at);
        assert_eq!(recv(&server), (b"again".to_vec(), alex_at));

        // what the server answers a guest goes back with its token
        server.send_to(b"to sam", sam_at).unwrap();
        assert_eq!(
            recv(&relay).0,
            Packet::data(sam, b"to sam").encode().unwrap()
        );
        assert_eq!(bridge.guests(), 2);

        // a guest closed by the relay loses its socket
        send(&relay, Packet::control(alex, PacketKind::Close), at);
        eventually("alex is gone", || bridge.guests() == 1);

        bridge.join();
        assert_eq!(
            recv(&relay).0,
            Packet::control(host, PacketKind::Close).encode().unwrap(),
            "a stopped bridge tells the relay"
        );
    }

    #[test]
    fn the_host_bridge_ends_when_the_relay_closes_the_session() {
        let (relay, server) = (socket(), socket());
        let host = token(1);
        let bridge = HostBridge::start(
            &relay.local_addr().unwrap().to_string(),
            host,
            server.local_addr().unwrap(),
        )
        .unwrap();
        let (_, at) = recv(&relay);
        send(&relay, Packet::control(token(9), PacketKind::Close), at);
        send(&relay, Packet::control(host, PacketKind::Close), at);
        eventually("the session ends", || bridge.ended().is_some());
        assert_eq!(bridge.ended(), Some(BridgeEnd::Closed));
        bridge.join();
    }

    #[test]
    fn the_host_bridge_serves_four_guests_at_most() {
        let (relay, server) = (socket(), socket());
        let bridge = HostBridge::start(
            &relay.local_addr().unwrap().to_string(),
            token(1),
            server.local_addr().unwrap(),
        )
        .unwrap();
        let (_, at) = recv(&relay);
        for guest in 0..MAX_GUESTS as u8 + 1 {
            send(&relay, Packet::data(token(10 + guest), b"hi"), at);
        }
        for _ in 0..MAX_GUESTS {
            recv(&server);
        }
        eventually("four guests", || bridge.guests() == MAX_GUESTS);
        server
            .set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        assert!(
            server.recv_from(&mut [0; 64]).is_err(),
            "the fifth is dropped"
        );
        bridge.join();
    }

    #[test]
    fn the_guest_bridge_wraps_and_unwraps_the_client_packets() {
        let (relay, client) = (socket(), socket());
        let guest = token(4);
        let bridge = GuestBridge::start(&relay.local_addr().unwrap().to_string(), guest).unwrap();
        let (hello, at) = recv(&relay);
        assert_eq!(
            hello,
            Packet::control(guest, PacketKind::Hello).encode().unwrap()
        );
        send(&relay, Packet::control(guest, PacketKind::Hello), at);
        eventually("the relay is reached", || bridge.reached());

        client.send_to(b"connect", bridge.local_addr()).unwrap();
        let (bytes, from) = recv(&relay);
        assert_eq!(bytes, Packet::data(guest, b"connect").encode().unwrap());
        assert_eq!(from, at, "always the same socket to the relay");
        send(&relay, Packet::data(guest, b"challenge"), at);
        assert_eq!(recv(&client), (b"challenge".to_vec(), bridge.local_addr()));
        // another token's packets are not for this bridge
        send(&relay, Packet::data(token(5), b"stray"), at);
        send(&relay, Packet::data(guest, b"next"), at);
        assert_eq!(recv(&client).0, b"next");

        send(&relay, Packet::control(guest, PacketKind::Close), at);
        eventually("the session ends", || bridge.ended().is_some());
        assert_eq!(bridge.ended(), Some(BridgeEnd::Closed));
        bridge.join();
    }

    #[test]
    fn a_stopped_guest_bridge_tells_the_relay() {
        let relay = socket();
        let guest = token(6);
        let bridge = GuestBridge::start(&relay.local_addr().unwrap().to_string(), guest).unwrap();
        recv(&relay);
        bridge.join();
        assert_eq!(
            recv(&relay).0,
            Packet::control(guest, PacketKind::Close).encode().unwrap()
        );
    }

    #[test]
    fn a_bridge_says_where_it_is_on_its_network_unless_it_does_not_punch() {
        let relay = socket();
        let guest = token(4);
        let bridge = GuestBridge::start(&relay.local_addr().unwrap().to_string(), guest).unwrap();
        let (bytes, at) = recv_kind(&relay, PacketKind::Candidates);
        let packet = decoded(&bytes);
        assert_eq!(packet.token, guest);
        let candidates = super::super::decode_candidates(packet.payload).unwrap();
        assert!(
            candidates.iter().any(|c| c.port() == at.port()),
            "its socket to the relay, which the punches leave from"
        );
        bridge.join();

        let quiet = GuestBridge::start_with(
            &relay.local_addr().unwrap().to_string(),
            guest,
            BridgeOptions { punch: false },
        )
        .unwrap();
        recv(&relay);
        relay
            .set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        let mut buffer = [0u8; 2048];
        while let Ok((len, _)) = relay.recv_from(&mut buffer) {
            assert_ne!(decoded(&buffer[..len]).kind, PacketKind::Candidates);
        }
        quiet.join();
    }

    #[test]
    fn paired_bridges_go_direct_and_the_game_crosses_without_the_relay() {
        let (relay, server, client) = (socket(), socket(), socket());
        let relay_at = relay.local_addr().unwrap().to_string();
        let (host, guest, punch) = (token(1), token(2), token(3));
        let host_bridge = HostBridge::start(&relay_at, host, server.local_addr().unwrap()).unwrap();
        let (_, host_at) = recv(&relay);
        let guest_bridge = GuestBridge::start(&relay_at, guest).unwrap();
        let (_, guest_at) = recv(&relay);
        assert_eq!(
            guest_bridge.route(),
            Route::Relayed,
            "nothing paired it yet"
        );

        // on 127.0.0.1, where the relay sees each side is where the other reaches it
        pair(&relay, guest, punch, guest_at, host_at);
        pair(&relay, guest, punch, host_at, guest_at);
        eventually("the guest goes direct", || {
            guest_bridge.route() == Route::Direct
        });

        // the game: the client's packets reach the server, its answers come back, all direct
        relay
            .set_read_timeout(Some(Duration::from_millis(10)))
            .unwrap();
        let mut buffer = [0u8; 2048];
        while relay.recv_from(&mut buffer).is_ok() {}
        client
            .send_to(b"connect", guest_bridge.local_addr())
            .unwrap();
        let (bytes, guest_on_server) = recv(&server);
        assert_eq!(bytes, b"connect");
        eventually("the host sees its guest direct", || {
            host_bridge.links()
                == vec![GuestLinkState {
                    account: Some(uuid::Uuid::from_u128(9)),
                    route: Route::Direct,
                }]
        });
        server.send_to(b"challenge", guest_on_server).unwrap();
        assert_eq!(
            recv(&client),
            (b"challenge".to_vec(), guest_bridge.local_addr())
        );
        while let Ok((len, _)) = relay.recv_from(&mut buffer) {
            let kind = decoded(&buffer[..len]).kind;
            assert_ne!(
                kind,
                PacketKind::Data,
                "no game packet went through the relay"
            );
        }
        guest_bridge.join();
        host_bridge.join();
    }

    #[test]
    fn a_pair_that_cannot_punch_plays_on_through_the_relay() {
        let (relay, client) = (socket(), socket());
        let relay_at = relay.local_addr().unwrap().to_string();
        let guest = token(2);
        let bridge = GuestBridge::start(&relay_at, guest).unwrap();
        let (_, at) = recv(&relay);
        // a host behind a NAT that lets nothing in: its candidate answers nothing
        let silent = socket();
        pair(&relay, guest, token(3), silent.local_addr().unwrap(), at);
        eventually("the bridge punches", || bridge.route() == Route::Punching);

        client.send_to(b"connect", bridge.local_addr()).unwrap();
        let (bytes, from) = recv_kind(&relay, PacketKind::Data);
        assert_eq!(bytes, Packet::data(guest, b"connect").encode().unwrap());
        assert_eq!(from, at);
        send(&relay, Packet::data(guest, b"challenge"), at);
        assert_eq!(recv(&client).0, b"challenge");
        // a stranger that knows the token cannot speak for the host
        silent
            .send_to(&Packet::data(guest, b"forged").encode().unwrap(), at)
            .unwrap();
        send(&relay, Packet::data(guest, b"next"), at);
        assert_eq!(recv(&client).0, b"next");
        bridge.join();
    }

    #[test]
    fn the_relay_is_reached_over_ipv4() {
        assert_eq!(
            resolve_ipv4("127.0.0.1:24000").unwrap(),
            "127.0.0.1:24000".parse::<SocketAddr>().unwrap()
        );
        assert!(resolve_ipv4("[::1]:24000").is_err());
    }
}
