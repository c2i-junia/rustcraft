//! The relay's UDP task: it reads each datagram, asks the sessions where it goes, and sends it.

use std::{
    io,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use rustcraft_protocol::relay::{Packet, HEADER_BYTES, MAX_PACKET_BYTES};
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
}
