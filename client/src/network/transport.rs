//! The transport of the connection to a server: netcode over a UDP socket on the desktop
//! (bevy_renet's `NetcodeClientTransport`), over a WebSocket to the hub's gateway in a browser
//! page (`web::WebClientTransport`), with the same methods, so that the rest of the game uses
//! `RenetClient` and `ClientTransport` alike on both.

use web_time::Duration;

use bevy_renet::netcode::ClientAuthentication;

use super::gateway::{GatewayRefusal, Route};

/// The transport of the connection, a resource beside `RenetClient`.
#[cfg(not(target_arch = "wasm32"))]
pub type ClientTransport = bevy_renet::netcode::NetcodeClientTransport;
/// The transport of the connection, a resource beside `RenetClient`.
#[cfg(target_arch = "wasm32")]
pub type ClientTransport = super::web::WebClientTransport;

/// What a transport tells of its end besides netcode's reason.
pub trait TransportEnd {
    /// Why the hub's gateway refused the connection, in a page: the error card says it rather
    /// than a server that does not answer. Never on the desktop.
    fn gateway_refusal(&self) -> Option<GatewayRefusal>;
}

#[cfg(not(target_arch = "wasm32"))]
impl TransportEnd for ClientTransport {
    fn gateway_refusal(&self) -> Option<GatewayRefusal> {
        None
    }
}

/// Opens the transport of a connection authenticated by `authentication`: a UDP socket to the
/// server at the address of `authentication` on the desktop, a WebSocket to the gateway for
/// `route` in a page.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_transport(
    current_time: Duration,
    authentication: ClientAuthentication,
    _route: &Route,
) -> Result<ClientTransport, String> {
    let socket = std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|err| err.to_string())?;
    shared::enlarge_socket_buffers(&socket);
    ClientTransport::new(current_time, authentication, socket).map_err(|err| err.to_string())
}

/// Opens the transport of a connection authenticated by `authentication`: a UDP socket to the
/// server at the address of `authentication` on the desktop, a WebSocket to the gateway for
/// `route` in a page.
#[cfg(target_arch = "wasm32")]
pub fn open_transport(
    current_time: Duration,
    authentication: ClientAuthentication,
    route: &Route,
) -> Result<ClientTransport, String> {
    ClientTransport::new(current_time, authentication, route)
}
