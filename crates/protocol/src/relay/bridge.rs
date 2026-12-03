//! The bridges between the game and the relay, in std alone: blocking sockets with a read
//! timeout, a thread per socket.
//!
//! - [`HostBridge`], in the host's game: one socket to the relay, and per guest a socket on
//!   127.0.0.1 connected to the integrated server, so that the server sees each guest as an
//!   address of its own. The packets of the relay are sorted by their guest token, and what the
//!   server answers on a guest's socket goes back to the relay with that token.
//! - [`GuestBridge`], in a guest's game: a socket on 127.0.0.1 that the client's netcode
//!   connects to as to a server, and one socket to the relay, never changed (the relay knows a
//!   guest by the address of its first packet). The header goes on the way out and comes off the
//!   way in.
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

use super::{Packet, PacketKind, RelayToken, HELLO_INTERVAL_SECS, MAX_PACKET_BYTES};

/// How long a blocked read waits before the thread looks whether it must stop: the longest a
/// stopped bridge keeps its threads.
const READ_TIMEOUT: Duration = Duration::from_millis(250);
/// The guests a host bridge serves at once: the relay's limit.
pub const MAX_GUESTS: usize = 4;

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

/// A socket to the relay: bound on every IPv4 address, connected to the relay, so that only
/// its datagrams come in.
fn relay_socket(relay: SocketAddr) -> io::Result<UdpSocket> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect(relay)?;
    socket.set_read_timeout(Some(READ_TIMEOUT))?;
    Ok(socket)
}

fn send_control(socket: &UdpSocket, token: RelayToken, kind: PacketKind) {
    if let Some(bytes) = Packet::control(token, kind).encode() {
        let _ = socket.send(&bytes);
    }
}

/// Whether a failed read only means that nothing came: a timeout, or the ICMP error of an
/// earlier send, which UDP reports on the next read of a connected socket.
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
    fn tick(&mut self, socket: &UdpSocket) {
        let due = self
            .last
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(HELLO_INTERVAL_SECS));
        if due {
            send_control(socket, self.token, PacketKind::Hello);
            self.last = Some(Instant::now());
        }
    }
}

/// The host's bridge: between the relay and the integrated server at `server`.
pub struct HostBridge {
    shared: Arc<Shared>,
    relay: Arc<UdpSocket>,
    token: RelayToken,
    guests: Arc<Mutex<HashMap<RelayToken, Guest>>>,
    thread: Option<JoinHandle<()>>,
}

/// A guest of the host's bridge: its socket to the server, and the thread that reads it.
struct Guest {
    alive: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl HostBridge {
    /// Opens the bridge of the session of `host_token` at `relay` (`host:port`) to the server at
    /// `server`.
    pub fn start(relay: &str, host_token: RelayToken, server: SocketAddr) -> io::Result<Self> {
        let relay = Arc::new(relay_socket(resolve_ipv4(relay)?)?);
        let shared = Arc::new(Shared::default());
        let guests = Arc::new(Mutex::new(HashMap::new()));
        let thread = {
            let (relay, shared, guests) = (relay.clone(), shared.clone(), guests.clone());
            thread::Builder::new()
                .name("relay-host".into())
                .spawn(move || host_loop(&relay, host_token, server, &shared, &guests))?
        };
        Ok(Self {
            shared,
            relay,
            token: host_token,
            guests,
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

    /// Why the bridge ended by itself, once it did.
    pub fn ended(&self) -> Option<BridgeEnd> {
        self.shared.end.lock().unwrap().clone()
    }

    /// Tells the relay the session is over and the threads to end, without waiting for them:
    /// they do within [`READ_TIMEOUT`].
    pub fn stop(&self) {
        if !self.shared.stop.swap(true, Ordering::AcqRel) {
            send_control(&self.relay, self.token, PacketKind::Close);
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

fn host_loop(
    relay: &Arc<UdpSocket>,
    host_token: RelayToken,
    server: SocketAddr,
    shared: &Arc<Shared>,
    guests: &Mutex<HashMap<RelayToken, Guest>>,
) {
    let mut hellos = Hellos {
        token: host_token,
        last: None,
    };
    let mut buffer = [0u8; MAX_PACKET_BYTES + 1];
    // The sockets to the server, by guest token; the threads that read them hold clones.
    let mut sockets: HashMap<RelayToken, Arc<UdpSocket>> = HashMap::new();
    while !shared.stopping() {
        hellos.tick(relay);
        let len = match relay.recv(&mut buffer) {
            Ok(len) => len,
            Err(error) if is_transient(&error) => continue,
            Err(error) => {
                shared.end(BridgeEnd::Failed(error.to_string()));
                break;
            }
        };
        let Some(packet) = Packet::decode(&buffer[..len]) else {
            continue;
        };
        match (packet.token == host_token, packet.kind) {
            (true, PacketKind::Hello) => shared.reached.store(true, Ordering::Release),
            (true, PacketKind::Close) => shared.end(BridgeEnd::Closed),
            (true, PacketKind::Data) => {}
            (false, PacketKind::Close) => {
                sockets.remove(&packet.token);
                if let Some(guest) = guests.lock().unwrap().remove(&packet.token) {
                    guest.alive.store(false, Ordering::Release);
                }
            }
            (false, PacketKind::Hello) => {}
            (false, PacketKind::Data) => {
                let socket = match sockets.get(&packet.token) {
                    Some(socket) => socket.clone(),
                    None => match new_guest(relay, packet.token, server, shared, guests) {
                        Ok(Some(socket)) => {
                            sockets.insert(packet.token, socket.clone());
                            socket
                        }
                        Ok(None) => continue,
                        Err(error) => {
                            shared.end(BridgeEnd::Failed(error.to_string()));
                            break;
                        }
                    },
                };
                let _ = socket.send(packet.payload);
            }
        }
    }
    // the guests' threads end with the bridge
    for (_, guest) in guests.lock().unwrap().drain() {
        guest.alive.store(false, Ordering::Release);
        let _ = guest.thread.join();
    }
}

/// Opens the socket of a new guest to the server and its thread, unless the bridge has
/// [`MAX_GUESTS`] already.
fn new_guest(
    relay: &Arc<UdpSocket>,
    token: RelayToken,
    server: SocketAddr,
    shared: &Arc<Shared>,
    guests: &Mutex<HashMap<RelayToken, Guest>>,
) -> io::Result<Option<Arc<UdpSocket>>> {
    let mut guests = guests.lock().unwrap();
    // the threads of guests the relay closed are done: free them
    guests.retain(|_, guest| !guest.thread.is_finished());
    if guests.len() >= MAX_GUESTS {
        return Ok(None);
    }
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    socket.connect(server)?;
    socket.set_read_timeout(Some(READ_TIMEOUT))?;
    let socket = Arc::new(socket);
    let alive = Arc::new(AtomicBool::new(true));
    let thread = {
        let (socket, relay, shared, alive) =
            (socket.clone(), relay.clone(), shared.clone(), alive.clone());
        thread::Builder::new()
            .name("relay-guest".into())
            .spawn(move || {
                let mut buffer = [0u8; MAX_PACKET_BYTES + 1];
                let mut out = [0u8; MAX_PACKET_BYTES];
                while alive.load(Ordering::Acquire) && !shared.stopping() {
                    let len = match socket.recv(&mut buffer) {
                        Ok(len) => len,
                        Err(error) if is_transient(&error) => continue,
                        Err(_) => break,
                    };
                    if let Some(len) = Packet::data(token, &buffer[..len]).encode_into(&mut out) {
                        let _ = relay.send(&out[..len]);
                    }
                }
            })?
    };
    guests.insert(token, Guest { alive, thread });
    Ok(Some(socket))
}

/// A guest's bridge: the client's netcode connects to [`GuestBridge::local_addr`].
pub struct GuestBridge {
    shared: Arc<Shared>,
    relay: Arc<UdpSocket>,
    token: RelayToken,
    local_addr: SocketAddr,
    threads: Vec<JoinHandle<()>>,
}

impl GuestBridge {
    /// Opens the bridge of the guest token `guest_token` at `relay` (`host:port`).
    pub fn start(relay: &str, guest_token: RelayToken) -> io::Result<Self> {
        let relay = Arc::new(relay_socket(resolve_ipv4(relay)?)?);
        let local = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        local.set_read_timeout(Some(READ_TIMEOUT))?;
        let local = Arc::new(local);
        let local_addr = local.local_addr()?;
        let shared = Arc::new(Shared::default());
        // where the client is: the source of its last packet
        let client: Arc<Mutex<Option<SocketAddr>>> = Arc::default();
        let outward = {
            let (local, relay, shared, client) =
                (local.clone(), relay.clone(), shared.clone(), client.clone());
            thread::Builder::new()
                .name("relay-out".into())
                .spawn(move || {
                    let mut buffer = [0u8; MAX_PACKET_BYTES + 1];
                    let mut out = [0u8; MAX_PACKET_BYTES];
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
                        let packet = Packet::data(guest_token, &buffer[..len]);
                        if let Some(len) = packet.encode_into(&mut out) {
                            let _ = relay.send(&out[..len]);
                        }
                    }
                })?
        };
        let inward = {
            let (local, relay, shared) = (local, relay.clone(), shared.clone());
            thread::Builder::new()
                .name("relay-in".into())
                .spawn(move || {
                    let mut hellos = Hellos {
                        token: guest_token,
                        last: None,
                    };
                    let mut buffer = [0u8; MAX_PACKET_BYTES + 1];
                    while !shared.stopping() {
                        hellos.tick(&relay);
                        let len = match relay.recv(&mut buffer) {
                            Ok(len) => len,
                            Err(error) if is_transient(&error) => continue,
                            Err(error) => {
                                shared.end(BridgeEnd::Failed(error.to_string()));
                                break;
                            }
                        };
                        let Some(packet) = Packet::decode(&buffer[..len]) else {
                            continue;
                        };
                        if packet.token != guest_token {
                            continue;
                        }
                        match packet.kind {
                            PacketKind::Hello => shared.reached.store(true, Ordering::Release),
                            PacketKind::Close => shared.end(BridgeEnd::Closed),
                            PacketKind::Data => {
                                let client = *client.lock().unwrap();
                                if let Some(client) = client {
                                    let _ = local.send_to(packet.payload, client);
                                }
                            }
                        }
                    }
                })?
        };
        Ok(Self {
            shared,
            relay,
            token: guest_token,
            local_addr,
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

    /// Why the bridge ended by itself, once it did.
    pub fn ended(&self) -> Option<BridgeEnd> {
        self.shared.end.lock().unwrap().clone()
    }

    /// Tells the relay this guest leaves and the threads to end, without waiting for them.
    pub fn stop(&self) {
        if !self.shared.stop.swap(true, Ordering::AcqRel) {
            send_control(&self.relay, self.token, PacketKind::Close);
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

#[cfg(test)]
mod tests {
    use super::*;

    const WAIT: Duration = Duration::from_secs(5);

    /// A socket on 127.0.0.1 that a test drives: the relay, the server or the client.
    fn socket() -> UdpSocket {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_read_timeout(Some(WAIT)).unwrap();
        socket
    }

    fn recv(socket: &UdpSocket) -> (Vec<u8>, SocketAddr) {
        let mut buffer = [0u8; 2048];
        let (len, from) = socket.recv_from(&mut buffer).expect("a datagram");
        (buffer[..len].to_vec(), from)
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
    fn the_relay_is_reached_over_ipv4() {
        assert_eq!(
            resolve_ipv4("127.0.0.1:24000").unwrap(),
            "127.0.0.1:24000".parse::<SocketAddr>().unwrap()
        );
        assert!(resolve_ipv4("[::1]:24000").is_err());
    }
}
