//! The renet channels of the game, and which channel each message travels on.

use std::time::Duration;

use bevy_renet::renet::{ChannelConfig, ConnectionConfig, SendType};

use crate::messages::{ClientToServerMessage, ServerToClientMessage};

const MAX_MEMORY: usize = 128 * 1024 * 1024;
/// The memory of each channel: the bytes of the messages sent and not acknowledged yet, at
/// most. What a channel has left (`channel_available_memory`) tells the bytes in flight.
pub const CHANNEL_MAX_MEMORY: usize = MAX_MEMORY;
const RESEND_TIME: Duration = Duration::from_millis(300);
/// What one update of a connection may send, the server's loop turning every 4 ms: about
/// 12 MB/s. A larger burst overflows the receive buffer of a client that reads it once a frame,
/// and every packet lost waits `RESEND_TIME` to be sent again.
const AVAILABLE_BYTES_PER_TICK: u64 = 48 * 1024;

/// The size asked for the send and receive buffers of the game sockets. The system may grant
/// less (`net.core.rmem_max` on Linux).
const SOCKET_BUFFER_BYTES: usize = 4 * 1024 * 1024;

/// Enlarges the buffers of a game socket, so that a burst of chunks waits in its receive
/// buffer for the next frame instead of being dropped. A refusal only leaves the system's size.
pub fn enlarge_socket_buffers(socket: &std::net::UdpSocket) {
    let socket = socket2::SockRef::from(socket);
    if let Err(err) = socket
        .set_recv_buffer_size(SOCKET_BUFFER_BYTES)
        .and_then(|()| socket.set_send_buffer_size(SOCKET_BUFFER_BYTES))
    {
        bevy_log::warn!("Could not enlarge the buffers of the game socket: {err}");
    }
}

pub const CTS_STANDARD_CHANNEL: u8 = 0;
pub const CTS_AUTH_CHANNEL: u8 = 1;

pub const STC_STANDARD_CHANNEL: u8 = 0;
pub const STC_CHUNK_DATA_CHANNEL: u8 = 1;
pub const STC_AUTH_CHANNEL: u8 = 2;
/// The motions of the mobs (`MobMotions`), unreliable: a lost one is followed by the next tick's.
pub const STC_MOB_MOTION_CHANNEL: u8 = 3;

/// Every channel of the game but that of the motions of the mobs is reliable and ordered.
fn reliable_ordered_channel(channel_id: u8) -> ChannelConfig {
    ChannelConfig {
        channel_id,
        max_memory_usage_bytes: MAX_MEMORY,
        send_type: SendType::ReliableOrdered {
            resend_time: RESEND_TIME,
        },
    }
}

/// A message on it is sent once, and dropped when the bandwidth of the update is spent.
fn unreliable_channel(channel_id: u8) -> ChannelConfig {
    ChannelConfig {
        channel_id,
        max_memory_usage_bytes: MAX_MEMORY,
        send_type: SendType::Unreliable,
    }
}

pub fn get_customized_client_to_server_channels() -> Vec<ChannelConfig> {
    [CTS_STANDARD_CHANNEL, CTS_AUTH_CHANNEL]
        .map(reliable_ordered_channel)
        .into()
}

/// In the order renet gives them the bandwidth of an update: the motions of the mobs first, as
/// an unreliable message left without bandwidth is dropped, not kept for the next update, and
/// the chunks of a join, or the states of thousands of mobs, would spend it all. The server
/// sends at most some 35 KiB of motions a tick (`MAX_MOTIONS_PER_TICK`), which leaves the
/// reliable channels the rest of the first update after the tick, and all of the others.
pub fn get_customized_server_to_client_channels() -> Vec<ChannelConfig> {
    vec![
        unreliable_channel(STC_MOB_MOTION_CHANNEL),
        reliable_ordered_channel(STC_STANDARD_CHANNEL),
        reliable_ordered_channel(STC_CHUNK_DATA_CHANNEL),
        reliable_ordered_channel(STC_AUTH_CHANNEL),
    ]
}

pub fn get_shared_renet_config() -> ConnectionConfig {
    ConnectionConfig {
        client_channels_config: get_customized_client_to_server_channels(),
        server_channels_config: get_customized_server_to_client_channels(),
        available_bytes_per_tick: AVAILABLE_BYTES_PER_TICK,
    }
}

pub trait ChannelResolvableExt {
    fn get_channel_id(&self) -> u8;
}

impl ChannelResolvableExt for ClientToServerMessage {
    fn get_channel_id(&self) -> u8 {
        match self {
            ClientToServerMessage::AuthRegisterRequest(_) => CTS_AUTH_CHANNEL,
            _ => CTS_STANDARD_CHANNEL,
        }
    }
}

impl ChannelResolvableExt for ServerToClientMessage {
    fn get_channel_id(&self) -> u8 {
        match self {
            ServerToClientMessage::WorldUpdate(_)
            | ServerToClientMessage::BlockUpdates(_)
            | ServerToClientMessage::ChunkUnloads(_)
            | ServerToClientMessage::ChunksUnchanged(_) => STC_CHUNK_DATA_CHANNEL,
            // read before the authentication too, when a player is refused
            ServerToClientMessage::AuthRegisterResponse(_)
            | ServerToClientMessage::Dismissed(_)
            | ServerToClientMessage::Transfer { .. }
            | ServerToClientMessage::AuthChallenge { .. } => STC_AUTH_CHANNEL,
            ServerToClientMessage::MobMotions(_) => STC_MOB_MOTION_CHANNEL,
            _ => STC_STANDARD_CHANNEL,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_direction_declares_its_channels_in_the_order_of_their_bandwidth() {
        let ids = |channels: Vec<ChannelConfig>| -> Vec<u8> {
            channels.iter().map(|channel| channel.channel_id).collect()
        };
        assert_eq!(ids(get_customized_client_to_server_channels()), [0, 1]);
        // the states of the mobs reliably, their motions on their own unreliable channel
        let states = ServerToClientMessage::MobStates(crate::messages::mob::MobStates {
            tick: 0,
            mobs: vec![],
        });
        assert_eq!(states.get_channel_id(), STC_STANDARD_CHANNEL);
        let motions =
            ServerToClientMessage::MobMotions(crate::messages::mob::MobMotions::new(0, &[]));
        assert_eq!(motions.get_channel_id(), STC_MOB_MOTION_CHANNEL);
        assert!(matches!(
            get_customized_server_to_client_channels()[0].send_type,
            SendType::Unreliable
        ));
        // the motions of the mobs, 3, first
        assert_eq!(
            ids(get_customized_server_to_client_channels()),
            [3, 0, 1, 2]
        );
    }
}
