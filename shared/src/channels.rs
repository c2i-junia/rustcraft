//! The renet channels of the game, and which channel each message travels on
//! (`docs/rfcs/netcode-v2.md`, §2). A reliable ordered channel holds every message after a lost
//! one until it is sent again: what goes at every tick (the inputs, the snapshots of the players
//! and the motions of the mobs) is unreliable, a lost one followed by the next, and the reliable
//! messages are split by how long they may wait, so that a burst of chunks never holds a block
//! edit or a blow.

use web_time::Duration;

use bevy_renet::renet::{ChannelConfig, ConnectionConfig, SendType};

use crate::messages::{ClientToServerMessage, ServerToClientMessage};

const MAX_MEMORY: usize = 128 * 1024 * 1024;
/// The memory of each channel: the bytes of the messages sent and not acknowledged yet, at
/// most. What a channel has left (`channel_available_memory`) tells the bytes in flight.
pub const CHANNEL_MAX_MEMORY: usize = MAX_MEMORY;
/// What one update of a connection may send, the server's loop turning every 4 ms: about
/// 12 MB/s. A larger burst overflows the receive buffer of a client that reads it once a frame,
/// and every packet lost waits the resend time of its channel to be sent again.
const AVAILABLE_BYTES_PER_TICK: u64 = 48 * 1024;

/// The size asked for the send and receive buffers of the game sockets. The system may grant
/// less (`net.core.rmem_max` on Linux).
#[cfg(not(target_arch = "wasm32"))]
const SOCKET_BUFFER_BYTES: usize = 4 * 1024 * 1024;

/// A browser has no UDP socket: nothing to enlarge.
#[cfg(target_arch = "wasm32")]
pub fn enlarge_socket_buffers(_socket: &std::net::UdpSocket) {}

/// Enlarges the buffers of a game socket, so that a burst of chunks waits in its receive
/// buffer for the next frame instead of being dropped. A refusal only leaves the system's size.
#[cfg(not(target_arch = "wasm32"))]
pub fn enlarge_socket_buffers(socket: &std::net::UdpSocket) {
    let socket = socket2::SockRef::from(socket);
    if let Err(err) = socket
        .set_recv_buffer_size(SOCKET_BUFFER_BYTES)
        .and_then(|()| socket.set_send_buffer_size(SOCKET_BUFFER_BYTES))
    {
        bevy_log::warn!("Could not enlarge the buffers of the game socket: {err}");
    }
}

/// The inputs of the player (`PlayerInputs`), unreliable: each packet carries the new inputs
/// with the `INPUT_REDUNDANCY` sent before them, so a lost one is made up by the next.
pub const CTS_INPUT_CHANNEL: u8 = 0;
/// Everything else the client sends: chat, commands, the chunks it keeps, trades...
pub const CTS_STANDARD_CHANNEL: u8 = 1;
/// The authentication.
pub const CTS_AUTH_CHANNEL: u8 = 2;

/// The snapshots of the players (`PlayerSnapshot`) and the motions of the mobs (`MobMotions`),
/// unreliable: a lost one is followed by the next tick's.
pub const STC_SNAPSHOT_CHANNEL: u8 = 0;
/// What a player sees happen and the prediction depends on: the block edits, the blows, the
/// players and the mobs that come and go, the states of the players when they change.
pub const STC_GAMEPLAY_CHANNEL: u8 = 1;
/// Chat, screens, the mods' panels, and everything not listed elsewhere.
pub const STC_STANDARD_CHANNEL: u8 = 2;
/// The authentication, `Dismissed` and `Transfer`, read before the game too.
pub const STC_AUTH_CHANNEL: u8 = 3;
/// The chunks, and the heavy assets of the world: the content, the scenery, the maps.
pub const STC_CHUNK_DATA_CHANNEL: u8 = 4;

/// Every channel of the server to its clients, in the order renet gives them the bandwidth of
/// an update: what a client reads them all through.
pub const STC_CHANNELS: [u8; 5] = [
    STC_SNAPSHOT_CHANNEL,
    STC_GAMEPLAY_CHANNEL,
    STC_STANDARD_CHANNEL,
    STC_AUTH_CHANNEL,
    STC_CHUNK_DATA_CHANNEL,
];

/// A message of the photos heavier than this many bytes carries the picture of a print: it goes
/// with the chunks, so that it never holds the chat.
const HEAVY_FEATURE_BYTES: usize = 4 * 1024;

/// The most inputs sent before the new ones of a frame that each packet of inputs carries
/// again (`docs/rfcs/netcode-v2.md`, §2): up to that many packets lost in a row lose no input.
pub const INPUT_REDUNDANCY: usize = 4;

fn reliable_ordered_channel(channel_id: u8, resend_ms: u64) -> ChannelConfig {
    ChannelConfig {
        channel_id,
        max_memory_usage_bytes: MAX_MEMORY,
        send_type: SendType::ReliableOrdered {
            resend_time: Duration::from_millis(resend_ms),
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

/// In the order renet gives them the bandwidth of an update: the inputs first.
pub fn get_customized_client_to_server_channels() -> Vec<ChannelConfig> {
    vec![
        unreliable_channel(CTS_INPUT_CHANNEL),
        reliable_ordered_channel(CTS_STANDARD_CHANNEL, 100),
        reliable_ordered_channel(CTS_AUTH_CHANNEL, 150),
    ]
}

/// How often a netcode server sends a keep-alive to a client it sent nothing else to: the
/// `NETCODE_SEND_RATE` of renetcode, which does not export it.
const NETCODE_KEEP_ALIVE: Duration = Duration::from_millis(250);

/// The resend time of the server's authentication: the challenge is the only message a
/// connected client gets before it asks to join, and it must leave the server silent long
/// enough for a keep-alive. Renetcode confirms a connection to the client with one keep-alive,
/// sent again only after `NETCODE_KEEP_ALIVE` without any other packet, and the client drops
/// every other packet until one comes: resent faster, the challenge would keep a lost keep-alive
/// from ever being sent again, and the client would wait on a server that talks to it until it
/// gave up ("Cannot reach").
const STC_AUTH_RESEND_MS: u64 = 300;
const _: () = assert!(STC_AUTH_RESEND_MS as u128 > NETCODE_KEEP_ALIVE.as_millis());

/// In the order renet gives them the bandwidth of an update: the snapshots first, as an
/// unreliable message left without bandwidth is dropped, not kept for the next update, and the
/// chunks of a join, or the states of thousands of mobs, would spend it all; the chunks last.
/// The server sends at most some 35 KiB of motions of mobs a tick (`MAX_MOTIONS_PER_TICK`) and
/// a few KiB of snapshots of players, which leaves the reliable channels the rest of the first
/// update after the tick, and all of the others.
pub fn get_customized_server_to_client_channels() -> Vec<ChannelConfig> {
    vec![
        unreliable_channel(STC_SNAPSHOT_CHANNEL),
        reliable_ordered_channel(STC_GAMEPLAY_CHANNEL, 90),
        reliable_ordered_channel(STC_STANDARD_CHANNEL, 100),
        reliable_ordered_channel(STC_AUTH_CHANNEL, STC_AUTH_RESEND_MS),
        reliable_ordered_channel(STC_CHUNK_DATA_CHANNEL, 250),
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
            ClientToServerMessage::PlayerInputs(_) => CTS_INPUT_CHANNEL,
            _ => CTS_STANDARD_CHANNEL,
        }
    }
}

impl ChannelResolvableExt for ServerToClientMessage {
    fn get_channel_id(&self) -> u8 {
        match self {
            ServerToClientMessage::PlayerSnapshot(_)
            | ServerToClientMessage::VehicleMotions(_)
            | ServerToClientMessage::MobMotions(_)
            | ServerToClientMessage::ItemMotions(_) => STC_SNAPSHOT_CHANNEL,
            // A block edit no longer waits behind the chunks: the client orders it against
            // its chunk by `BlockUpdate::generation`
            ServerToClientMessage::BlockUpdates(_)
            | ServerToClientMessage::Vehicles(_)
            | ServerToClientMessage::BlockCracks(_)
            | ServerToClientMessage::PlayerSpawn(_)
            | ServerToClientMessage::PlayerLeft(_)
            | ServerToClientMessage::PlayerState(_)
            | ServerToClientMessage::OwnInventory(_)
            | ServerToClientMessage::OwnVitals(_)
            | ServerToClientMessage::PlayerStruck(_)
            | ServerToClientMessage::PlayerSlain(_)
            | ServerToClientMessage::PlayerLooks(_)
            | ServerToClientMessage::MobUpdate(_)
            | ServerToClientMessage::MobStates(_)
            | ServerToClientMessage::MobRemoved(..)
            | ServerToClientMessage::MobSlain(_)
            | ServerToClientMessage::MobOutOfView(_)
            | ServerToClientMessage::DroppedItems(_)
            | ServerToClientMessage::PortalUpdates(_)
            | ServerToClientMessage::PortalShot { .. }
            | ServerToClientMessage::Ziplines(_)
            | ServerToClientMessage::EtherColumns(_)
            | ServerToClientMessage::ChestLids(_)
            | ServerToClientMessage::LightningStrike { .. }
            | ServerToClientMessage::Blast { .. }
            | ServerToClientMessage::PrimedTnts(_)
            | ServerToClientMessage::SpellCast(_)
            | ServerToClientMessage::SpellImpact(_)
            | ServerToClientMessage::GlyphLearned(_)
            | ServerToClientMessage::ItemCooldown { .. }
            | ServerToClientMessage::BuildZones(_) => STC_GAMEPLAY_CHANNEL,
            // read before the authentication too, when a player is refused
            ServerToClientMessage::AuthRegisterResponse(_)
            | ServerToClientMessage::Dismissed(_)
            | ServerToClientMessage::Transfer { .. }
            | ServerToClientMessage::AuthChallenge { .. } => STC_AUTH_CHANNEL,
            // In order with the chunks: the content before the chunks whose blocks it defines
            ServerToClientMessage::WorldUpdate(_)
            | ServerToClientMessage::ChunkUnloads(_)
            | ServerToClientMessage::ChunksUnchanged(_)
            | ServerToClientMessage::Content(_)
            | ServerToClientMessage::Scenery(_)
            | ServerToClientMessage::PaperMap { .. }
            | ServerToClientMessage::Decorations(_) => STC_CHUNK_DATA_CHANNEL,
            // The pictures of the prints: heavy, as the maps
            ServerToClientMessage::Feature(msg)
                if msg.feature == crate::world::photos::PHOTOS_FEATURE
                    && msg.payload.len() > HEAVY_FEATURE_BYTES =>
            {
                STC_CHUNK_DATA_CHANNEL
            }
            _ => STC_STANDARD_CHANNEL,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::mob::{MobMotions, MobStates};
    use crate::messages::{
        BlockUpdate, OwnVitals, PlayerFrameInput, PlayerSnapshot, PlayerStruck, WorldUpdate,
    };

    #[test]
    fn the_picture_of_a_print_goes_with_the_chunks_and_a_word_of_the_photos_does_not() {
        use crate::features::FeatureCodec;
        use crate::world::photos::{PhotoMeta, PhotoNews};
        let print = PhotoNews::Print {
            id: 1,
            jpeg: vec![0; 64 * 1024],
            meta: PhotoMeta::default(),
        };
        let printed = PhotoNews::Printed { id: 1 };
        let channel = |news: PhotoNews| {
            ServerToClientMessage::Feature(news.encode().unwrap()).get_channel_id()
        };
        assert_eq!(channel(print), STC_CHUNK_DATA_CHANNEL);
        assert_eq!(channel(printed), STC_STANDARD_CHANNEL);
    }

    fn ids(channels: Vec<ChannelConfig>) -> Vec<u8> {
        channels.iter().map(|channel| channel.channel_id).collect()
    }

    #[test]
    fn each_direction_declares_its_channels_in_the_order_of_their_bandwidth() {
        assert_eq!(
            ids(get_customized_client_to_server_channels()),
            [CTS_INPUT_CHANNEL, CTS_STANDARD_CHANNEL, CTS_AUTH_CHANNEL]
        );
        // the snapshots first, the chunks last
        assert_eq!(
            ids(get_customized_server_to_client_channels()),
            STC_CHANNELS
        );
        assert_eq!(STC_CHANNELS, [0, 1, 2, 3, 4]);
    }

    /// What goes at every tick is unreliable, and the rest is reliable and ordered, with the
    /// shortest resend time for what the game waits on most.
    #[test]
    fn the_real_time_channels_are_unreliable_and_the_others_resend_by_urgency() {
        let resend = |channels: Vec<ChannelConfig>, id: u8| match channels
            .into_iter()
            .find(|channel| channel.channel_id == id)
            .unwrap()
            .send_type
        {
            SendType::ReliableOrdered { resend_time } => Some(resend_time.as_millis()),
            SendType::Unreliable => None,
            SendType::ReliableUnordered { .. } => panic!("no unordered channel"),
        };
        let up = get_customized_client_to_server_channels;
        assert_eq!(resend(up(), CTS_INPUT_CHANNEL), None);
        assert_eq!(resend(up(), CTS_STANDARD_CHANNEL), Some(100));
        assert_eq!(resend(up(), CTS_AUTH_CHANNEL), Some(150));
        let down = get_customized_server_to_client_channels;
        assert_eq!(resend(down(), STC_SNAPSHOT_CHANNEL), None);
        assert_eq!(resend(down(), STC_GAMEPLAY_CHANNEL), Some(90));
        assert_eq!(resend(down(), STC_STANDARD_CHANNEL), Some(100));
        // slower than the keep-alives of netcode: a connection whose keep-alive was lost gets
        // another one between two challenges
        let auth = resend(down(), STC_AUTH_CHANNEL).unwrap();
        assert!(auth > NETCODE_KEEP_ALIVE.as_millis());
        assert_eq!(resend(down(), STC_CHUNK_DATA_CHANNEL), Some(250));
    }

    /// The server confirms a connection with one keep-alive, and then sends the challenge of
    /// the authentication until the client acknowledges it. A client whose keep-alive was lost
    /// still connects and reads the challenge: the official lobby once kept a player on "Cannot
    /// reach" while it resent the challenge too often for netcode to send another keep-alive.
    #[test]
    fn a_client_whose_keep_alive_was_lost_still_reads_the_challenge() {
        use bevy_renet::netcode::{
            ClientAuthentication, NetcodeClientTransport, NetcodeServerTransport,
            ServerAuthentication, ServerConfig,
        };
        use bevy_renet::renet::{RenetClient, RenetServer, ServerEvent};
        use std::net::UdpSocket;
        use web_time::SystemTime;

        /// The type of a netcode packet, in the low bits of its first byte.
        const KEEP_ALIVE: u8 = 4;

        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        // The client talks to the server through a relay, which loses the first keep-alive
        let server_socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let server_addr = server_socket.local_addr().unwrap();
        let relay = UdpSocket::bind("127.0.0.1:0").unwrap();
        relay.set_nonblocking(true).unwrap();
        let relay_addr = relay.local_addr().unwrap();
        let config = ServerConfig {
            current_time: now,
            max_clients: 1,
            protocol_id: crate::PROTOCOL_HASH,
            public_addresses: vec![relay_addr],
            authentication: ServerAuthentication::Unsecure,
        };
        let mut server = RenetServer::new(get_shared_renet_config());
        let mut server_transport = NetcodeServerTransport::new(config, server_socket).unwrap();
        let client_socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let client_addr = client_socket.local_addr().unwrap();
        let authentication = ClientAuthentication::Unsecure {
            protocol_id: crate::PROTOCOL_HASH,
            client_id: 7,
            server_addr: relay_addr,
            user_data: None,
        };
        let mut client = RenetClient::new(get_shared_renet_config());
        let mut client_transport =
            NetcodeClientTransport::new(now, authentication, client_socket).unwrap();

        let challenge = vec![1, 2, 3];
        let mut lost_keep_alive = false;
        let mut buffer = [0u8; 2048];
        // the loopback hands each datagram over as it is sent
        let mut forward = |lost_keep_alive: &mut bool| {
            while let Ok((len, from)) = relay.recv_from(&mut buffer) {
                let packet = &buffer[..len];
                if from == client_addr {
                    relay.send_to(packet, server_addr).unwrap();
                } else if !*lost_keep_alive && packet[0] & 0x0f == KEEP_ALIVE {
                    *lost_keep_alive = true;
                } else {
                    relay.send_to(packet, client_addr).unwrap();
                }
            }
        };
        let step = Duration::from_millis(10);
        // two seconds of steps: the connection gives up after more
        for _ in 0..200 {
            client.update(step);
            client_transport.update(step, &mut client).unwrap();
            client_transport.send_packets(&mut client).unwrap();
            forward(&mut lost_keep_alive);
            server.update(step);
            server_transport.update(step, &mut server).unwrap();
            while let Some(event) = server.get_event() {
                if let ServerEvent::ClientConnected { client_id } = event {
                    server.send_message(client_id, STC_AUTH_CHANNEL, challenge.clone());
                }
            }
            server_transport.send_packets(&mut server);
            forward(&mut lost_keep_alive);
            if let Some(message) = client.receive_message(STC_AUTH_CHANNEL) {
                assert!(lost_keep_alive, "the relay lost no keep-alive");
                assert_eq!(message.as_ref(), challenge.as_slice());
                return;
            }
        }
        panic!(
            "the client never read the challenge (keep-alive lost: {lost_keep_alive}, connected: {})",
            client.is_connected()
        );
    }

    /// Whether a client built with the changes of the protocol `client_changes` gets connected
    /// to a server built with `server_changes`, within two seconds of netcode's handshake.
    fn connects(server_changes: &[&str], client_changes: &[&str]) -> bool {
        use bevy_renet::netcode::{
            ClientAuthentication, NetcodeClientTransport, NetcodeServerTransport,
            ServerAuthentication, ServerConfig,
        };
        use bevy_renet::renet::{RenetClient, RenetServer};
        use rustcraft_protocol::ProtocolVersion;
        use std::net::UdpSocket;
        use std::time::SystemTime;

        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        let server_socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let server_addr = server_socket.local_addr().unwrap();
        let config = ServerConfig {
            current_time: now,
            max_clients: 1,
            protocol_id: ProtocolVersion::of_changes(server_changes).unwrap().hash,
            public_addresses: vec![server_addr],
            authentication: ServerAuthentication::Unsecure,
        };
        let mut server = RenetServer::new(get_shared_renet_config());
        let mut server_transport = NetcodeServerTransport::new(config, server_socket).unwrap();
        let authentication = ClientAuthentication::Unsecure {
            protocol_id: ProtocolVersion::of_changes(client_changes).unwrap().hash,
            client_id: 7,
            server_addr,
            user_data: None,
        };
        let mut client = RenetClient::new(get_shared_renet_config());
        let client_socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut client_transport =
            NetcodeClientTransport::new(now, authentication, client_socket).unwrap();

        let step = Duration::from_millis(10);
        for _ in 0..200 {
            client.update(step);
            // a refusal is an error of the transport: the client is not connected either way
            if client_transport.update(step, &mut client).is_err() {
                return false;
            }
            let _ = client_transport.send_packets(&mut client);
            server.update(step);
            server_transport.update(step, &mut server).unwrap();
            server_transport.send_packets(&mut server);
            if client.is_connected() && !server.clients_id().is_empty() {
                return true;
            }
        }
        false
    }

    /// Two branches that each added one change of the protocol reach the same number: the
    /// handshake compares the hash of the changes, so each refuses the other instead of
    /// misreading its messages, as it refuses a build one change behind.
    #[test]
    fn a_server_lets_in_only_a_client_built_from_the_same_changes_of_the_protocol() {
        use rustcraft_protocol::ProtocolVersion;

        let baseline = "0001-baseline-149.md";
        let ender_chest = [baseline, "ender-chest.md"];
        let party_key = [baseline, "party-team-key.md"];
        assert_eq!(
            ProtocolVersion::of_changes(&ender_chest).unwrap().id,
            ProtocolVersion::of_changes(&party_key).unwrap().id,
        );

        assert!(connects(&ender_chest, &ender_chest), "the same build");
        assert!(!connects(&ender_chest, &party_key), "another branch");
        assert!(!connects(&ender_chest, &[baseline]), "an older client");
        assert!(!connects(&[baseline], &ender_chest), "an older server");
    }

    #[test]
    fn each_message_travels_on_the_channel_of_its_urgency() {
        let inputs = ClientToServerMessage::PlayerInputs(vec![PlayerFrameInput::default()]);
        assert_eq!(inputs.get_channel_id(), CTS_INPUT_CHANNEL);
        assert_eq!(
            ClientToServerMessage::CachedChunks(vec![]).get_channel_id(),
            CTS_STANDARD_CHANNEL
        );
        assert_eq!(
            ClientToServerMessage::SetRenderDistance(8).get_channel_id(),
            CTS_STANDARD_CHANNEL
        );

        for (message, channel) in [
            (
                ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
                    tick: 0,
                    own: None,
                    others: vec![],
                }),
                STC_SNAPSHOT_CHANNEL,
            ),
            (
                ServerToClientMessage::MobMotions(MobMotions::new(0, &[])),
                STC_SNAPSHOT_CHANNEL,
            ),
            (
                // the dropped items' motions as the mobs', their states and removals reliably
                ServerToClientMessage::ItemMotions(Default::default()),
                STC_SNAPSHOT_CHANNEL,
            ),
            (
                ServerToClientMessage::DroppedItems(Default::default()),
                STC_GAMEPLAY_CHANNEL,
            ),
            (
                ServerToClientMessage::MobRemoved(0, None),
                STC_GAMEPLAY_CHANNEL,
            ),
            (
                // the states of the mobs reliably, their motions in the snapshots
                ServerToClientMessage::MobStates(MobStates {
                    tick: 0,
                    mobs: vec![],
                }),
                STC_GAMEPLAY_CHANNEL,
            ),
            (
                ServerToClientMessage::BlockUpdates(crate::messages::BlockUpdates {
                    ack_input_seq: 7,
                    updates: vec![BlockUpdate {
                        position: bevy::math::IVec3::ZERO,
                        block: None,
                        generation: Some(1),
                    }],
                }),
                STC_GAMEPLAY_CHANNEL,
            ),
            (
                // the cracks of the blocks being mined, reliably: the last one mends them
                ServerToClientMessage::BlockCracks(vec![crate::messages::BlockCrack {
                    position: bevy::math::IVec3::ZERO,
                    progress: 0,
                    miner: None,
                }]),
                STC_GAMEPLAY_CHANNEL,
            ),
            (
                ServerToClientMessage::PlayerStruck(PlayerStruck {
                    striker: 1,
                    target: 2,
                    kind: crate::players::melee::StruckKind::Plain,
                    at: bevy::math::Vec3::ZERO,
                }),
                STC_GAMEPLAY_CHANNEL,
            ),
            (
                ServerToClientMessage::OwnVitals(OwnVitals::default()),
                STC_GAMEPLAY_CHANNEL,
            ),
            (ServerToClientMessage::PlayerLeft(1), STC_GAMEPLAY_CHANNEL),
            (
                ServerToClientMessage::SystemChat(Default::default()),
                STC_STANDARD_CHANNEL,
            ),
            (
                ServerToClientMessage::Dismissed(String::new()),
                STC_AUTH_CHANNEL,
            ),
            (
                ServerToClientMessage::WorldUpdate(WorldUpdate::default()),
                STC_CHUNK_DATA_CHANNEL,
            ),
            (
                ServerToClientMessage::ChunksUnchanged(vec![]),
                STC_CHUNK_DATA_CHANNEL,
            ),
            (
                ServerToClientMessage::Scenery(vec![]),
                STC_CHUNK_DATA_CHANNEL,
            ),
        ] {
            assert_eq!(message.get_channel_id(), channel, "{message:?}");
        }
    }
}
