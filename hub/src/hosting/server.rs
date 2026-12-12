//! The relay's UDP task: it reads each datagram, asks the sessions where it goes, and sends it.

use std::{
    io,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use rustcraft_protocol::relay::{Packet, HEADER_BYTES, MAX_PACKET_BYTES};

use super::relay::encode_outgoing;
use tokio::{net::UdpSocket, task::JoinHandle};

use super::{Outgoing, Relay};

/// How often silent sessions and guests are looked for.
const EXPIRE_EVERY: Duration = Duration::from_secs(5);

/// Binds the relay's socket at `listen` and runs it in a task.
pub async fn spawn(relay: Arc<Relay>, listen: SocketAddr) -> io::Result<JoinHandle<()>> {
    let socket = Arc::new(UdpSocket::bind(listen).await?);
    tracing::info!(listen = %socket.local_addr()?, "the relay is up");
    // A second relay on the same state would never be told about: the first socket stays.
    let _ = relay.socket.set(socket.clone());
    Ok(tokio::spawn(run(relay, socket)))
}

async fn run(relay: Arc<Relay>, socket: Arc<UdpSocket>) {
    // One byte more than the largest packet, so that a larger datagram is seen and dropped.
    let mut buffer = [0u8; MAX_PACKET_BYTES + 1];
    let mut expire = tokio::time::interval(EXPIRE_EVERY);
    loop {
        tokio::select! {
            received = socket.recv_from(&mut buffer) => {
                let (len, from) = match received {
                    Ok(received) => received,
                    // An ICMP error of an earlier send, on some systems: not fatal.
                    Err(error) => {
                        tracing::debug!(%error, "relay receive");
                        continue;
                    }
                };
                let datagram = &buffer[..len];
                let out = relay.with_sessions(|s| s.route(from, datagram, Instant::now()));
                send(&socket, datagram, &out).await;
            }
            _ = expire.tick() => {
                let now = Instant::now();
                let out = relay.with_sessions(|s| s.expire(now));
                relay.joins.prune(now);
                send(&socket, &[], &out).await;
            }
        }
    }
}

/// Sends `out`, whose forwards are of `datagram`. A failed send is dropped, as UDP would.
async fn send(socket: &UdpSocket, datagram: &[u8], out: &[Outgoing]) {
    for outgoing in out {
        let result = match *outgoing {
            Outgoing::Forward { to } => socket.send_to(datagram, to).await,
            Outgoing::Control { to, token, kind } => {
                let mut bytes = [0; HEADER_BYTES];
                Packet::control(token, kind).encode_into(&mut bytes);
                socket.send_to(&bytes, to).await
            }
            Outgoing::Peer { to, .. } => match encode_outgoing(outgoing) {
                Some(bytes) => socket.send_to(&bytes, to).await,
                None => continue,
            },
        };
        if let Err(error) = result {
            tracing::debug!(%error, "relay send");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosting::RelayConfig;
    use rustcraft_protocol::relay::PacketKind;
    use uuid::Uuid;

    async fn recv(socket: &UdpSocket) -> Vec<u8> {
        let mut buffer = [0u8; 2048];
        let (len, _) = tokio::time::timeout(Duration::from_secs(5), socket.recv_from(&mut buffer))
            .await
            .expect("an answer of the relay")
            .unwrap();
        buffer[..len].to_vec()
    }

    #[tokio::test]
    async fn a_guest_and_its_host_talk_through_the_relay() {
        let relay = Arc::new(Relay::new(Some(RelayConfig {
            public: "127.0.0.1:0".into(),
            max_sessions: 1,
        })));
        spawn(relay.clone(), "127.0.0.1:0".parse().unwrap())
            .await
            .unwrap();
        let address = relay.socket.get().unwrap().local_addr().unwrap();
        let now = Instant::now();
        let (code, host_token) = relay
            .with_sessions(|s| s.open(Uuid::from_u128(1), &mut rand::rngs::OsRng, now, &mut vec![]))
            .unwrap();
        let guest_token = relay
            .with_sessions(|s| s.join(&code, Uuid::from_u128(2), &mut rand::rngs::OsRng, now))
            .unwrap();

        let host = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let guest = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let hello = Packet::control(host_token, PacketKind::Hello)
            .encode()
            .unwrap();
        host.send_to(&hello, address).await.unwrap();
        assert_eq!(recv(&host).await, hello, "the relay answers the hello");

        let to_host = Packet::data(guest_token, b"connect").encode().unwrap();
        guest.send_to(&to_host, address).await.unwrap();
        assert_eq!(
            recv(&host).await,
            to_host,
            "as it was, guest token included"
        );
        let to_guest = Packet::data(guest_token, b"challenge").encode().unwrap();
        host.send_to(&to_guest, address).await.unwrap();
        assert_eq!(recv(&guest).await, to_guest);

        // Closing the session from a route tells both.
        let mut out = Vec::new();
        relay.with_sessions(|s| s.close(Uuid::from_u128(1), Instant::now(), &mut out));
        relay.send_now(&out);
        assert_eq!(
            Packet::decode(&recv(&host).await).unwrap().kind,
            PacketKind::Close
        );
        assert_eq!(
            Packet::decode(&recv(&guest).await).unwrap(),
            Packet::control(guest_token, PacketKind::Close)
        );
    }

    /// A world opened to a friend, as the games run it: the host's integrated server behind its
    /// bridge, the friend's client behind its own, both on 127.0.0.1 with the relay between them.
    mod game {
        use std::net::UdpSocket as StdSocket;

        use renetcode::{
            ClientAuthentication, NetcodeClient, NetcodeServer, ServerAuthentication, ServerConfig,
            ServerResult,
        };
        use rustcraft_protocol::relay::{
            bridge::{BridgeOptions, GuestBridge, HostBridge},
            punch::Route,
        };

        use super::*;

        const PROTOCOL: u64 = 7;
        const WAIT: Duration = Duration::from_secs(10);

        struct World {
            relay: Arc<Relay>,
            host: HostBridge,
            guest: GuestBridge,
            server: StdSocket,
        }

        /// A relay, a session, its host's bridge to a server socket and a friend's bridge.
        async fn open(guest_options: BridgeOptions) -> World {
            let relay = Arc::new(Relay::new(Some(RelayConfig {
                public: "127.0.0.1:0".into(),
                max_sessions: 1,
            })));
            spawn(relay.clone(), "127.0.0.1:0".parse().unwrap())
                .await
                .unwrap();
            let at = relay
                .socket
                .get()
                .unwrap()
                .local_addr()
                .unwrap()
                .to_string();
            let now = Instant::now();
            let (code, host_token) = relay
                .with_sessions(|s| {
                    s.open(Uuid::from_u128(1), &mut rand::rngs::OsRng, now, &mut vec![])
                })
                .unwrap();
            let guest_token = relay
                .with_sessions(|s| s.join(&code, Uuid::from_u128(2), &mut rand::rngs::OsRng, now))
                .unwrap();
            let server = StdSocket::bind("127.0.0.1:0").unwrap();
            server
                .set_read_timeout(Some(Duration::from_millis(5)))
                .unwrap();
            let host = HostBridge::start(&at, host_token, server.local_addr().unwrap()).unwrap();
            wait("the host reaches the relay", || host.reached()).await;
            let guest = GuestBridge::start_with(&at, guest_token, guest_options).unwrap();
            wait("the friend reaches the relay", || guest.reached()).await;
            World {
                relay,
                host,
                guest,
                server,
            }
        }

        async fn wait(what: &str, done: impl Fn() -> bool) {
            let start = Instant::now();
            while !done() {
                assert!(start.elapsed() < WAIT, "never: {what}");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }

        fn relayed_bytes(relay: &Relay) -> u64 {
            relay.with_sessions(|s| s.totals().relayed.bytes)
        }

        /// Connects a netcode client to the bridge's address, as the game's client does, and
        /// has a payload cross each way: whether it all worked within [`WAIT`].
        fn play(server_socket: &StdSocket, bridge: SocketAddr) -> bool {
            let client_socket = StdSocket::bind("127.0.0.1:0").unwrap();
            client_socket
                .set_read_timeout(Some(Duration::from_millis(5)))
                .unwrap();
            let mut server = NetcodeServer::new(ServerConfig {
                current_time: Duration::ZERO,
                max_clients: 4,
                protocol_id: PROTOCOL,
                public_addresses: vec![bridge],
                authentication: ServerAuthentication::Unsecure,
            });
            let mut client = NetcodeClient::new(
                Duration::ZERO,
                ClientAuthentication::Unsecure {
                    protocol_id: PROTOCOL,
                    client_id: 42,
                    server_addr: bridge,
                    user_data: None,
                },
            )
            .unwrap();
            let (mut to_server, mut to_client) = (false, false);
            let start = Instant::now();
            let mut last = start;
            let mut buffer = [0u8; 1500];
            while start.elapsed() < WAIT {
                let elapsed = last.elapsed();
                last = Instant::now();
                if let Some((packet, to)) = client.update(elapsed) {
                    client_socket.send_to(packet, to).unwrap();
                }
                if client.is_connected() && !to_server {
                    let (to, packet) = client.generate_payload_packet(b"hello host").unwrap();
                    client_socket.send_to(packet, to).unwrap();
                }
                if let Ok((len, from)) = server_socket.recv_from(&mut buffer) {
                    match server.process_packet(from, &mut buffer[..len]) {
                        ServerResult::PacketToSend { addr, payload }
                        | ServerResult::ClientConnected { addr, payload, .. } => {
                            server_socket.send_to(payload, addr).unwrap();
                        }
                        ServerResult::Payload { client_id, payload } => {
                            to_server |= payload == b"hello host";
                            let (addr, packet) = server
                                .generate_payload_packet(client_id, b"hello friend")
                                .unwrap();
                            server_socket.send_to(packet, addr).unwrap();
                        }
                        _ => {}
                    }
                }
                server.update(elapsed);
                for id in server.clients_id() {
                    if let ServerResult::PacketToSend { addr, payload } = server.update_client(id) {
                        server_socket.send_to(payload, addr).unwrap();
                    }
                }
                if let Ok((len, _)) = client_socket.recv_from(&mut buffer) {
                    if let Some(payload) = client.process_packet(&mut buffer[..len]) {
                        to_client |= payload == b"hello friend";
                    }
                }
                if to_server && to_client {
                    return true;
                }
            }
            false
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn a_friend_plays_straight_with_the_host_once_the_punch_works() {
            let world = open(BridgeOptions::default()).await;
            wait("the friend's path is direct", || {
                world.guest.route() == Route::Direct
            })
            .await;
            let before = relayed_bytes(&world.relay);
            let bridge = world.guest.local_addr();
            let World {
                relay,
                host,
                guest,
                server,
            } = world;
            let played = tokio::task::spawn_blocking(move || play(&server, bridge))
                .await
                .unwrap();
            assert!(played, "the game connects and talks");
            assert_eq!(host.direct_guests(), 1);
            assert_eq!(
                relayed_bytes(&relay),
                before,
                "no game packet went through the relay"
            );
            guest.join();
            host.join();
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn a_friend_whose_bridge_cannot_punch_plays_through_the_relay() {
            let world = open(BridgeOptions { punch: false }).await;
            let bridge = world.guest.local_addr();
            let World {
                relay,
                host,
                guest,
                server,
            } = world;
            let before = relayed_bytes(&relay);
            let played = tokio::task::spawn_blocking(move || play(&server, bridge))
                .await
                .unwrap();
            assert!(played, "the game connects and talks");
            assert_eq!(guest.route(), Route::Relayed);
            assert_eq!(host.direct_guests(), 0);
            assert!(
                relayed_bytes(&relay) > before,
                "the game went through the relay"
            );
            guest.join();
            host.join();
        }
    }
}
