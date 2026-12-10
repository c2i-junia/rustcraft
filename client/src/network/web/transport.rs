//! The transport of the connection in a page: renetcode's `NetcodeClient`, as bevy_renet's UDP
//! transport drives it, over a WebSocket to the hub's gateway (`GatewaySocket`) instead of a UDP
//! socket. The packets of netcode cross the gateway unchanged; those of a friend's world are
//! framed for the relay (`network::gateway`), as the guest bridge of the desktop frames them.

use std::io;
use web_time::{Duration, Instant};

use bevy::prelude::*;
use bevy_renet::netcode::{
    ClientAuthentication, NetcodeDisconnectReason, NetcodeError, NetcodeTransportError,
};
use bevy_renet::RenetClient;
use renetcode::NetcodeClient;
use rustcraft_protocol::relay::{PacketKind, RelayToken, HELLO_INTERVAL_SECS, MAX_PACKET_BYTES};

use super::socket::GatewaySocket;
use crate::network::gateway::{
    frame_for_relay, gateway_url, read_from_relay, relay_control, FromRelay, GatewayRefusal, Route,
};
use crate::network::transport::TransportEnd;

/// The relay of a friend's world, for a guest: its token and its `Hello`s.
struct Relay {
    token: RelayToken,
    last_hello: Option<Instant>,
    /// The relay ended the session, or the host closed the world to this guest.
    closed: bool,
}

/// The transport of the connection in a page: the methods of bevy_renet's
/// `NetcodeClientTransport` the game uses.
#[derive(Resource)]
pub struct WebClientTransport {
    socket: GatewaySocket,
    netcode: NetcodeClient,
    /// The hub whose gateway this is, which its refusals name.
    hub: String,
    relay: Option<Relay>,
    /// A packet framed for the relay.
    framed: Vec<u8>,
}

impl WebClientTransport {
    /// Opens the gateway of the hub of the account (`super::gateway`) to the server of `route`
    /// and starts the netcode connection over it.
    pub fn new(
        current_time: Duration,
        authentication: ClientAuthentication,
        route: &Route,
    ) -> Result<Self, String> {
        let gateway =
            super::gateway().ok_or_else(|| "no hub to reach the servers through".to_string())?;
        let url = gateway_url(&gateway.hub, &route.to)
            .ok_or_else(|| format!("{} is not the address of a hub", gateway.hub))?;
        let netcode = NetcodeClient::new(current_time, authentication)
            .map_err(|err| format!("the connection cannot be made: {err}"))?;
        info!(
            "Reaching {} through the gateway of {}",
            route.to, gateway.hub
        );
        let socket = GatewaySocket::open(&url, &gateway.session)
            .map_err(|err| format!("the gateway of {} cannot be opened: {err}", gateway.hub))?;
        Ok(Self {
            socket,
            netcode,
            hub: gateway.hub,
            relay: route.relay.map(|token| Relay {
                token,
                last_hello: None,
                closed: false,
            }),
            framed: vec![0; MAX_PACKET_BYTES],
        })
    }

    /// If the client is disconnected, the reason.
    pub fn disconnect_reason(&self) -> Option<NetcodeDisconnectReason> {
        self.netcode.disconnect_reason()
    }

    /// Tells the server the client leaves, at once, and closes the gateway after it.
    pub fn disconnect(&mut self) {
        if !self.netcode.is_disconnected() {
            match self.netcode.disconnect() {
                Ok((_, packet)) => {
                    send(&mut self.socket, &mut self.relay, &mut self.framed, packet);
                }
                Err(err) => error!("Failed to generate the disconnect packet: {err}"),
            }
        }
        if let Some(relay) = &self.relay {
            if let Some(close) = relay_control(relay.token, PacketKind::Close) {
                self.socket.send(&close);
            }
        }
        self.socket.close();
    }

    /// Sends the packets the client queued. Called every frame.
    pub fn send_packets(&mut self, client: &mut RenetClient) -> Result<(), NetcodeTransportError> {
        if let Some(reason) = self.netcode.disconnect_reason() {
            return Err(NetcodeError::Disconnected(reason).into());
        }
        for packet in client.get_packets_to_send() {
            let (_, payload) = self.netcode.generate_payload_packet(&packet)?;
            send(&mut self.socket, &mut self.relay, &mut self.framed, payload);
        }
        Ok(())
    }

    /// Advances the connection by `duration` and reads what the server sent.
    pub fn update(
        &mut self,
        duration: Duration,
        client: &mut RenetClient,
    ) -> Result<(), NetcodeTransportError> {
        if let Some(reason) = self.netcode.disconnect_reason() {
            client.disconnect_due_to_transport();
            return Err(NetcodeError::Disconnected(reason).into());
        }
        if let Some(error) = client.disconnect_reason() {
            let (_, packet) = self.netcode.disconnect()?;
            send(&mut self.socket, &mut self.relay, &mut self.framed, packet);
            return Err(error.into());
        }
        if self.netcode.is_connected() {
            client.set_connected();
        } else if self.netcode.is_connecting() {
            client.set_connecting();
        }

        for mut datagram in self.socket.receive() {
            let start = match &mut self.relay {
                None => 0,
                Some(relay) => match read_from_relay(relay.token, &datagram) {
                    FromRelay::Data(start) => start,
                    FromRelay::Hello => continue,
                    FromRelay::Close => {
                        relay.closed = true;
                        continue;
                    }
                    FromRelay::Other => continue,
                },
            };
            if let Some(payload) = self.netcode.process_packet(&mut datagram[start..]) {
                client.process_packet(payload);
            }
        }

        // the gateway, or the relay, ended the connection: what came before it was read
        if let Some(end) = self.end() {
            client.disconnect_due_to_transport();
            return Err(NetcodeTransportError::IO(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                end,
            )));
        }

        if let Some(relay) = &mut self.relay {
            let due = relay
                .last_hello
                .is_none_or(|last| last.elapsed() >= Duration::from_secs(HELLO_INTERVAL_SECS));
            if due {
                relay.last_hello = Some(Instant::now());
                if let Some(hello) = relay_control(relay.token, PacketKind::Hello) {
                    self.socket.send(&hello);
                }
            }
        }

        if let Some((packet, _)) = self.netcode.update(duration) {
            send(&mut self.socket, &mut self.relay, &mut self.framed, packet);
        }
        Ok(())
    }

    /// Why the connection ended besides netcode: the gateway closed, or the relay did.
    fn end(&self) -> Option<String> {
        if let Some(closed) = self.socket.closed() {
            return Some(format!(
                "the gateway closed the connection ({} {})",
                closed.code, closed.reason
            ));
        }
        self.relay
            .as_ref()
            .filter(|relay| relay.closed)
            .map(|_| "the relay closed the friend's world".to_string())
    }
}

impl TransportEnd for WebClientTransport {
    fn gateway_refusal(&self) -> Option<GatewayRefusal> {
        self.socket.closed()?.refusal(&self.hub)
    }
}

/// Sends the netcode packet `packet` through `socket`, framed for the relay when it goes
/// through one.
fn send(socket: &mut GatewaySocket, relay: &mut Option<Relay>, framed: &mut [u8], packet: &[u8]) {
    match relay {
        None => socket.send(packet),
        Some(relay) => {
            if let Some(len) = frame_for_relay(relay.token, packet, framed) {
                socket.send(&framed[..len]);
            }
        }
    }
}
