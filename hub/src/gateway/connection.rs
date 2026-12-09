//! A connection of the gateway: its refusal, or its session, its socket, and the datagrams both
//! ways until either side ends.

use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket};
use bytes::BytesMut;
use futures_util::SinkExt;
use rustcraft_protocol::api::ErrorCode;
use serde::Deserialize;
use tokio::{
    net::UdpSocket,
    time::{Instant, MissedTickBehavior},
};

use super::{close, Gateway, GatewayState, Permit, Refusal, Upstream};
use crate::sessions::Session;

/// The most a message may be, read and refused with 1009 when larger than a datagram. A
/// larger one fails the WebSocket as it is read.
pub(super) const MESSAGE_CAP: usize = 64 * 1024;
/// The WebSocket's read buffer: the browser sends datagrams, small.
pub(super) const READ_BUFFER: usize = 16 * 1024;
/// The buffer the server's datagrams are read into, taken again once the WebSocket sent them:
/// one allocation for many datagrams.
const DOWN_BLOCK: usize = 64 * 1024;
/// The server's datagrams sent to the browser at once, before the gateway reads the browser's.
const DOWN_BATCH: usize = 64;
/// How long a close waits for the browser's.
const CLOSE_WAIT: Duration = Duration::from_secs(2);
/// The answer to the session.
const OK: &str = r#"{"ok":true}"#;

/// The first message.
#[derive(Deserialize)]
struct Hello {
    session: String,
}

/// How a connection ends.
enum End {
    /// The browser closed, or went away: nothing more to send.
    Gone,
    /// The gateway closes, with this code and reason.
    Close(u16, &'static str),
}

pub(super) async fn run(
    state: GatewayState,
    mut ws: WebSocket,
    to: String,
    admission: Result<(Permit, Upstream), Refusal>,
) {
    let (end, _permit) = match admission {
        Err(refusal) => {
            match refusal {
                Refusal::Full => tracing::warn!("gateway: full, a connection refused"),
                _ => tracing::debug!(to = %to, ?refusal, "gateway: refused"),
            }
            let (code, reason) = refusal.close();
            (End::Close(code, reason), None)
        }
        Ok((permit, upstream)) => (serve(&state, &mut ws, &to, upstream).await, Some(permit)),
    };
    match end {
        End::Close(code, reason) => {
            let frame = CloseFrame {
                code,
                reason: Utf8Bytes::from_static(reason),
            };
            if ws.send(Message::Close(Some(frame))).await.is_ok() {
                // the browser answers with its close, after which the connection ends
                let _ = tokio::time::timeout(CLOSE_WAIT, async {
                    while let Some(Ok(_)) = ws.recv().await {}
                })
                .await;
            }
        }
        // sends the answer to the browser's close, if it closed
        End::Gone => {
            let _ = tokio::time::timeout(CLOSE_WAIT, ws.close()).await;
        }
    }
}

/// The session, the socket, then the datagrams.
async fn serve(state: &GatewayState, ws: &mut WebSocket, to: &str, upstream: Upstream) -> End {
    let gateway = &state.gateway;
    let token = match hello(ws, gateway.limits.auth_timeout).await {
        Ok(token) => token,
        Err(end) => return end,
    };
    let account = match &state.sessions {
        Some(db) => match Session::from_token(db, &token, None).await {
            Ok(session) => Some(session.account_id),
            Err(error) if error.code == ErrorCode::Internal => {
                return End::Close(1011, "The hub failed. Try again.")
            }
            Err(_) => return End::Close(close::UNAUTHORIZED, "Log in first."),
        },
        None => None,
    };
    let socket = match bind(&upstream).await {
        Ok(socket) => socket,
        Err(error) => {
            tracing::warn!(to, host = %upstream.host, %error, "gateway: cannot reach the server");
            return End::Close(1011, "The hub cannot reach this server.");
        }
    };
    gateway
        .totals
        .opened
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if ws
        .send(Message::Text(Utf8Bytes::from_static(OK)))
        .await
        .is_err()
    {
        return End::Gone;
    }
    tracing::debug!(to, ?account, "gateway: open");
    let mut flow = Flow::new(Instant::now());
    let end = pump(ws, &socket, gateway, &mut flow).await;
    flow.publish(gateway);
    tracing::debug!(
        to,
        ?account,
        up = flow.up_total,
        down = flow.down_total,
        end = match end {
            End::Gone => "browser",
            End::Close(_, reason) => reason,
        },
        "gateway: closed"
    );
    end
}

/// The session of the first message, a text `{"session": "…"}` within `timeout`.
async fn hello(ws: &mut WebSocket, timeout: Duration) -> Result<String, End> {
    let refused = End::Close(
        close::UNAUTHORIZED,
        r#"The first message must be {"session": …}."#,
    );
    let deadline = Instant::now() + timeout;
    loop {
        let message = match tokio::time::timeout_at(deadline, ws.recv()).await {
            Err(_) => return Err(End::Close(close::UNAUTHORIZED, "No session in time.")),
            Ok(None | Some(Err(_)) | Some(Ok(Message::Close(_)))) => return Err(End::Gone),
            Ok(Some(Ok(message))) => message,
        };
        match message {
            Message::Text(text) => {
                return serde_json::from_str::<Hello>(text.as_str())
                    .map(|hello| hello.session)
                    .map_err(|_| refused)
            }
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => return Err(refused),
        }
    }
}

/// A socket of its own, on an ephemeral port, connected to the server: it receives the server's
/// datagrams only.
async fn bind(upstream: &Upstream) -> io::Result<UdpSocket> {
    let mut addresses: Vec<SocketAddr> =
        tokio::net::lookup_host((upstream.host.as_str(), upstream.port))
            .await?
            .collect();
    // the worlds answer over IPv4 only
    addresses.sort_by_key(|address| !address.is_ipv4());
    let address = *addresses
        .first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no address"))?;
    let local: SocketAddr = match address {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let socket = UdpSocket::bind(local).await?;
    socket.connect(address).await?;
    Ok(socket)
}

/// What a connection carried, counted on its own and added to the gateway's totals now and then.
struct Flow {
    /// A datagram went either way since the last tick.
    active: bool,
    /// The tick that last saw a datagram.
    heard: Instant,
    /// The second under way, and what the browser sent in it.
    second: Instant,
    packets: u32,
    bytes: u64,
    /// Not yet added to the totals.
    up: u64,
    down: u64,
    up_total: u64,
    down_total: u64,
}

impl Flow {
    fn new(now: Instant) -> Self {
        Self {
            active: false,
            heard: now,
            second: now,
            packets: 0,
            bytes: 0,
            up: 0,
            down: 0,
            up_total: 0,
            down_total: 0,
        }
    }

    /// Counts a datagram of the browser; false past its rate.
    fn up(&mut self, len: usize, gateway: &Gateway) -> bool {
        self.active = true;
        self.up += len as u64;
        self.up_total += len as u64;
        self.packets += 1;
        self.bytes += len as u64;
        self.packets <= gateway.limits.up_packets && self.bytes <= gateway.limits.up_bytes
    }

    fn down(&mut self, len: usize) {
        self.active = true;
        self.down += len as u64;
        self.down_total += len as u64;
    }

    /// At a tick: whether the connection was idle too long; starts a new second.
    fn tick(&mut self, now: Instant, idle: Duration) -> bool {
        if now.duration_since(self.second) >= Duration::from_secs(1) {
            self.second = now;
            self.packets = 0;
            self.bytes = 0;
        }
        if std::mem::take(&mut self.active) {
            self.heard = now;
        }
        now.duration_since(self.heard) >= idle
    }

    fn publish(&mut self, gateway: &Gateway) {
        let totals = &gateway.totals;
        let ordering = std::sync::atomic::Ordering::Relaxed;
        totals
            .up_bytes
            .fetch_add(std::mem::take(&mut self.up), ordering);
        totals
            .down_bytes
            .fetch_add(std::mem::take(&mut self.down), ordering);
    }
}

/// Makes room for a datagram larger than any the gateway carries, so that one is seen.
fn room(down: &mut BytesMut, max_datagram: usize) {
    if down.capacity() - down.len() <= max_datagram {
        down.reserve(DOWN_BLOCK.max(max_datagram + 1));
    }
}

/// The datagrams both ways, until either side ends.
async fn pump(ws: &mut WebSocket, socket: &UdpSocket, gateway: &Gateway, flow: &mut Flow) -> End {
    let limits = gateway.limits;
    let mut down = BytesMut::with_capacity(DOWN_BLOCK);
    let period = (limits.idle / 4).clamp(Duration::from_millis(10), Duration::from_secs(1));
    let mut ticks = tokio::time::interval(period);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        room(&mut down, limits.max_datagram);
        tokio::select! {
            message = ws.recv() => match message {
                None | Some(Ok(Message::Close(_))) => return End::Gone,
                Some(Err(error)) => {
                    return match too_large(error) {
                        true => End::Close(1009, "A message is larger than a datagram."),
                        false => End::Gone,
                    }
                }
                Some(Ok(Message::Binary(datagram))) => {
                    if datagram.len() > limits.max_datagram {
                        return End::Close(1009, "A message is larger than a datagram.");
                    }
                    if !flow.up(datagram.len(), gateway) {
                        return End::Close(close::OVER_LIMIT, "Too many datagrams.");
                    }
                    // A refused send (the server's port closed, as an ICMP error said) is a
                    // datagram lost, as UDP would lose it.
                    let _ = socket.send(&datagram).await;
                }
                Some(Ok(Message::Text(_))) => {
                    return End::Close(1003, "Only binary messages after the session.");
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            },
            received = socket.recv_buf(&mut down) => {
                // A browser that stops reading (a frozen tab) holds its place no longer than an
                // idle one.
                let batch = forward(ws, socket, &mut down, received, flow, limits.max_datagram);
                if !matches!(tokio::time::timeout(limits.idle, batch).await, Ok(Ok(()))) {
                    return End::Gone;
                }
            }
            now = ticks.tick() => {
                if flow.tick(now, limits.idle) {
                    return End::Close(close::IDLE, "No datagram for too long.");
                }
                flow.publish(gateway);
            }
        }
    }
}

/// Sends the browser the datagram `received`, then those already there, in one write. An error
/// received is that of an ICMP message for an earlier send (the server not listening yet), and
/// not fatal. Err when the browser is gone.
async fn forward(
    ws: &mut WebSocket,
    socket: &UdpSocket,
    down: &mut BytesMut,
    mut received: io::Result<usize>,
    flow: &mut Flow,
    max_datagram: usize,
) -> Result<(), axum::Error> {
    let mut batch = 0;
    while let Ok(len) = received {
        let datagram = down.split().freeze();
        if len <= max_datagram {
            flow.down(len);
            ws.feed(Message::Binary(datagram)).await?;
        }
        batch += 1;
        if batch == DOWN_BATCH {
            break;
        }
        room(down, max_datagram);
        received = socket.try_recv_buf(down);
    }
    if batch > 0 {
        ws.flush().await?;
    }
    Ok(())
}

/// Whether reading failed on a message larger than the WebSocket reads at all.
fn too_large(error: axum::Error) -> bool {
    matches!(
        error.into_inner().downcast_ref::<tungstenite::Error>(),
        Some(tungstenite::Error::Capacity(_))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gateway::Limits;

    fn gateway(up_packets: u32, up_bytes: u64) -> Gateway {
        Gateway {
            limits: Limits {
                up_packets,
                up_bytes,
                ..Limits::default()
            },
            ..Gateway::default()
        }
    }

    #[test]
    fn the_browser_s_rate_is_counted_by_the_second() {
        let gateway = gateway(3, 1000);
        let start = Instant::now();
        let mut flow = Flow::new(start);
        assert!((0..3).all(|_| flow.up(10, &gateway)));
        assert!(!flow.up(10, &gateway), "a fourth datagram in the second");
        flow.tick(start + Duration::from_secs(1), Duration::from_secs(30));
        assert!(flow.up(10, &gateway), "a new second");
        assert!(!flow.up(1000, &gateway), "over the bytes of the second");
    }

    #[test]
    fn a_connection_is_idle_after_its_time_without_a_datagram_either_way() {
        let idle = Duration::from_secs(30);
        let start = Instant::now();
        let mut flow = Flow::new(start);
        assert!(!flow.tick(start + Duration::from_secs(29), idle));
        flow.down(100);
        assert!(!flow.tick(start + Duration::from_secs(31), idle), "heard");
        assert!(!flow.tick(start + Duration::from_secs(60), idle));
        assert!(flow.tick(start + Duration::from_secs(61), idle));
    }

    #[test]
    fn the_datagrams_are_added_to_the_totals_once() {
        let gateway = gateway(10, 10_000);
        let mut flow = Flow::new(Instant::now());
        flow.up(100, &gateway);
        flow.down(1000);
        flow.publish(&gateway);
        flow.publish(&gateway);
        assert_eq!(gateway.totals.bytes(), 1100);
        assert_eq!((flow.up_total, flow.down_total), (100, 1000));
    }
}
