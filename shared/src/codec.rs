//! How a message becomes bytes on the wire and back: bincode behind a tag of one byte, which
//! says whether lz4 compressed it. A message whose bincode is under `COMPRESSION_THRESHOLD`
//! bytes (the inputs, the snapshots, most events) goes as it is: lz4 gains nothing on a few
//! dozens of bytes and costs time at every tick. A larger one is compressed, behind its size.
//! The decoders bound the decompressed size before allocating anything.
//!
//! What the game keeps in files (the chunks and the containers of a save, the paper maps, the
//! chunks a client keeps) is `encode_stored`: bincode then lz4 with a size prefix, and no tag,
//! as every file written before the tag.

use bevy_log::trace;
use bincode::Options;

use crate::utils::format_bytes;

/// The tag of a payload whose bincode follows as it is.
const RAW: u8 = 0;
/// The tag of a payload whose bincode follows compressed by lz4, behind its size on 4 bytes.
const LZ4: u8 = 1;

/// The size of the bincode of a message under which it is sent uncompressed.
pub const COMPRESSION_THRESHOLD: usize = 128;

pub fn game_message_to_payload<T: serde::Serialize>(message: T) -> Vec<u8> {
    let encoded = to_bincode(&message);
    if encoded.len() < COMPRESSION_THRESHOLD {
        let mut payload = Vec::with_capacity(1 + encoded.len());
        payload.push(RAW);
        payload.extend_from_slice(&encoded);
        return payload;
    }
    let compressed = compress(&encoded);
    let mut payload = Vec::with_capacity(1 + compressed.len());
    payload.push(LZ4);
    payload.extend_from_slice(&compressed);
    payload
}

/// What is kept in a file: bincode, then lz4 with its size prefix, without the tag of a
/// message. Read back by `decode_stored`.
pub fn encode_stored<T: serde::Serialize>(value: T) -> Vec<u8> {
    compress(&to_bincode(&value))
}

fn to_bincode<T: serde::Serialize>(value: &T) -> Vec<u8> {
    // Neither step can fail on a value of the game: they write to memory, and lz4 only refuses
    // inputs of about 2 GiB
    bincode::options()
        .serialize(value)
        .expect("a game message serializes to memory")
}

fn compress(encoded: &[u8]) -> Vec<u8> {
    let output = lz4::block::compress(encoded, None, true)
        .expect("a game message is far below the lz4 size limit");
    if encoded.len() > 1024 {
        trace!(
            "Original payload size: {}",
            format_bytes(encoded.len() as u64)
        );
        trace!(
            "Compressed payload of size: {}",
            format_bytes(output.len() as u64)
        );
    }
    output
}

/// A 64-bit FNV-1a hash of `bytes`: the same in every process and build, unlike the hashers of
/// the standard library, for what is kept on disk or compared across the network.
pub fn stable_hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The `stable_hash` of the bincode of `value`: two values hash alike when they would be sent
/// alike, which tells the server whether a state changed since it was last sent.
pub fn state_hash<T: serde::Serialize>(value: &T) -> u64 {
    stable_hash(&to_bincode(value))
}

/// Largest decompressed message accepted from the network.
pub const MAX_DECOMPRESSED_MESSAGE_SIZE: usize = 64 * 1024 * 1024;

/// Largest decompressed message accepted from a client, an unauthenticated one included.
///
/// The largest legitimate one is a batch of inputs: at most about 75 bytes each (two varint
/// times, a transform of 40 bytes, a handful of actions), a client sending the new ones of a
/// frame with the last `INPUT_REDUNDANCY` before them, and those of a frame that had none
/// waiting for the next one, so around 2000 after a two second stall at 1000 frames per second,
/// that is about 150 KiB. 1 MiB leaves a margin of about seven. Chat and authentication
/// messages are far smaller, the latter about 16 KiB with the pixels of an imported skin.
pub const MAX_CLIENT_MESSAGE_SIZE: usize = 1024 * 1024;

pub fn payload_to_game_message<T: serde::de::DeserializeOwned>(
    payload: &[u8],
) -> Result<T, bincode::Error> {
    payload_to_game_message_limited(payload, MAX_DECOMPRESSED_MESSAGE_SIZE)
}

/// Decodes a message whose decompressed size is at most `max_size`.
pub fn payload_to_game_message_limited<T: serde::de::DeserializeOwned>(
    payload: &[u8],
    max_size: usize,
) -> Result<T, bincode::Error> {
    match payload.split_first() {
        Some((&RAW, encoded)) => {
            if encoded.len() > max_size {
                return Err(invalid(format!(
                    "uncompressed message of {} bytes is too large",
                    encoded.len()
                )));
            }
            bincode::options().deserialize(encoded)
        }
        Some((&LZ4, compressed)) => decode_stored_limited(compressed, max_size),
        Some((tag, _)) => Err(invalid(format!("unknown compression tag {tag}"))),
        None => Err(invalid("empty payload".into())),
    }
}

/// Reads what `encode_stored` wrote.
pub fn decode_stored<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, bincode::Error> {
    decode_stored_limited(bytes, MAX_DECOMPRESSED_MESSAGE_SIZE)
}

/// Reads what `encode_stored` wrote, whose decompressed size is at most `max_size`.
pub fn decode_stored_limited<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    max_size: usize,
) -> Result<T, bincode::Error> {
    // lz4 trusts the 4-byte little-endian size prefix to size its allocation: check it first
    let Some(prefix) = bytes.first_chunk::<4>() else {
        return Err(invalid("payload shorter than its size prefix".into()));
    };
    let announced_size = u32::from_le_bytes(*prefix) as usize;
    if announced_size > max_size {
        return Err(invalid(format!(
            "announced decompressed size {announced_size} is too large"
        )));
    }
    let decompressed_payload = lz4::block::decompress(bytes, None)?;
    bincode::options().deserialize(&decompressed_payload)
}

fn invalid(reason: String) -> bincode::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, reason).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::{ChannelResolvableExt, STC_CHUNK_DATA_CHANNEL, STC_GAMEPLAY_CHANNEL};
    use crate::messages::{
        ChatMessageRequest, ClientToServerMessage, FullChatMessage, ServerToClientMessage,
    };

    /// A payload of the lz4 kind: its tag, then `rest`.
    fn compressed(rest: &[u8]) -> Vec<u8> {
        let mut payload = vec![LZ4];
        payload.extend_from_slice(rest);
        payload
    }

    #[test]
    fn client_to_server_message_round_trips() {
        let message = ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: "hello".into(),
        });
        let payload = game_message_to_payload(message.clone());
        let decoded: ClientToServerMessage = payload_to_game_message(&payload).unwrap();
        assert_eq!(decoded, message);
    }

    #[test]
    fn server_to_client_message_round_trips() {
        let chat_message = FullChatMessage {
            content: "hi".into(),
            author: "steve".into(),
            timestamp: 42,
        };
        let payload =
            game_message_to_payload(ServerToClientMessage::ChatMessage(chat_message.clone()));
        let decoded: ServerToClientMessage = payload_to_game_message(&payload).unwrap();
        match decoded {
            ServerToClientMessage::ChatMessage(decoded) => assert_eq!(decoded, chat_message),
            other => panic!("unexpected variant: {other:?}"),
        }
    }

    /// A small message goes as its bincode behind the tag, which costs a byte; one of
    /// `COMPRESSION_THRESHOLD` bytes or more is compressed.
    #[test]
    fn a_message_under_the_threshold_goes_uncompressed_and_a_larger_one_compressed() {
        let chat = |length: usize| {
            ClientToServerMessage::ChatMessage(ChatMessageRequest {
                content: "a".repeat(length),
            })
        };
        let bincode_len = |message: &ClientToServerMessage| to_bincode(message).len();
        // the largest under the threshold, and the smallest at it
        let small = (0..COMPRESSION_THRESHOLD)
            .map(chat)
            .rfind(|message| bincode_len(message) < COMPRESSION_THRESHOLD)
            .unwrap();
        let large = (0..2 * COMPRESSION_THRESHOLD)
            .map(chat)
            .find(|message| bincode_len(message) >= COMPRESSION_THRESHOLD)
            .unwrap();

        let payload = game_message_to_payload(&small);
        assert_eq!(payload[0], RAW);
        assert_eq!(payload[1..], to_bincode(&small));
        assert_eq!(
            payload_to_game_message::<ClientToServerMessage>(&payload).unwrap(),
            small
        );

        let payload = game_message_to_payload(&large);
        assert_eq!(payload[0], LZ4);
        // a run of one letter compresses well
        assert!(payload.len() < bincode_len(&large), "{}", payload.len());
        assert_eq!(
            payload_to_game_message::<ClientToServerMessage>(&payload).unwrap(),
            large
        );
    }

    /// The inputs of a frame are under the threshold: they go uncompressed, at every frame. The
    /// snapshot of a player, with its whole movement, is over it, and still reads back.
    #[test]
    fn the_inputs_of_a_frame_go_uncompressed_and_a_snapshot_reads_back() {
        use crate::messages::{OwnMotion, PlayerFrameInput, PlayerSnapshot};
        use crate::players::MovementState;
        let input = PlayerFrameInput {
            seq: 1_000,
            time_ms: 1_700_000_000_000,
            delta_ms: 16,
            inputs: [crate::messages::NetworkAction::MoveForward].into(),
            ..Default::default()
        };
        let payload = game_message_to_payload(ClientToServerMessage::PlayerInputs(vec![input]));
        assert_eq!(payload[0], RAW, "{} bytes", payload.len());

        let snapshot = ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
            tick: 123_456,
            own: Some(OwnMotion {
                last_ack_seq: 1_000,
                last_ack_time: 1_700_000_000_000,
                inventory_seq: 990,
                movement: MovementState::default(),
                orientation: bevy::math::Quat::IDENTITY,
                parries: 0,
                inputs_made_up: 0,
                input_buffer_margin: -1,
                place_wait_ms: 200,
            }),
            others: Vec::new(),
        });
        let payload = game_message_to_payload(&snapshot);
        let ServerToClientMessage::PlayerSnapshot(read) =
            payload_to_game_message::<ServerToClientMessage>(&payload).unwrap()
        else {
            panic!("not a snapshot");
        };
        assert_eq!(read.tick, 123_456);
        assert_eq!(read.own.unwrap().inventory_seq, 990);
    }

    /// A file of a save is what it was before the tag of the messages: lz4 of the bincode
    /// with its size prefix, read back as it was written.
    #[test]
    fn what_is_stored_has_no_tag_and_reads_back() {
        let value = ("a chunk", vec![7u32; 300]);
        let stored = encode_stored(&value);
        let legacy = lz4::block::compress(&to_bincode(&value), None, true).unwrap();
        assert_eq!(stored, legacy);
        assert_eq!(
            decode_stored::<(String, Vec<u32>)>(&stored)
                .unwrap()
                .1
                .len(),
            300
        );
        // a message is not a file: its tag is in the way
        assert!(decode_stored::<(String, Vec<u32>)>(&game_message_to_payload(&value)).is_err());
    }

    #[test]
    fn block_updates_round_trip_on_the_gameplay_channel() {
        use crate::messages::BlockUpdate;
        use crate::world::{BlockData, BlockDirection, BlockId};
        use bevy::math::IVec3;

        let updates = vec![
            BlockUpdate {
                position: IVec3::new(-3, 70, 12),
                block: Some(BlockData::new(BlockId::Stone, BlockDirection::Front)),
                generation: Some(42),
            },
            BlockUpdate {
                position: IVec3::new(4, 5, 6),
                block: None,
                generation: None,
            },
        ];
        let updates = crate::messages::BlockUpdates {
            ack_input_seq: 12,
            updates,
        };
        let message = ServerToClientMessage::BlockUpdates(updates.clone());
        assert_eq!(message.get_channel_id(), STC_GAMEPLAY_CHANNEL);

        let payload = game_message_to_payload(message);
        match payload_to_game_message::<ServerToClientMessage>(&payload).unwrap() {
            ServerToClientMessage::BlockUpdates(decoded) => assert_eq!(decoded, updates),
            other => panic!("unexpected variant: {other:?}"),
        }
    }

    #[test]
    fn chunk_unloads_round_trip_on_the_world_channel() {
        use bevy::math::IVec3;

        let chunks = vec![IVec3::new(-4, 0, 7), IVec3::new(3, -1, 2)];
        let message = ServerToClientMessage::ChunkUnloads(chunks.clone());
        assert_eq!(message.get_channel_id(), STC_CHUNK_DATA_CHANNEL);

        let payload = game_message_to_payload(message);
        match payload_to_game_message::<ServerToClientMessage>(&payload).unwrap() {
            ServerToClientMessage::ChunkUnloads(decoded) => assert_eq!(decoded, chunks),
            other => panic!("unexpected variant: {other:?}"),
        }
    }

    #[test]
    fn decoding_an_empty_slice_is_an_error() {
        assert!(payload_to_game_message::<ClientToServerMessage>(&[]).is_err());
        assert!(decode_stored::<ClientToServerMessage>(&[]).is_err());
    }

    #[test]
    fn decoding_an_unknown_tag_is_an_error() {
        let mut payload = game_message_to_payload(ClientToServerMessage::Exit);
        payload[0] = 2;
        let error = payload_to_game_message::<ClientToServerMessage>(&payload).unwrap_err();
        assert!(
            error.to_string().contains("unknown compression tag"),
            "{error}"
        );
    }

    #[test]
    fn decoding_a_forged_size_prefix_is_rejected_before_allocating() {
        for announced in [
            MAX_DECOMPRESSED_MESSAGE_SIZE as u32 + 1,
            i32::MAX as u32,
            u32::MAX,
        ] {
            let mut stored = announced.to_le_bytes().to_vec();
            stored.extend_from_slice(&[0x10, 0x00]);
            let error =
                payload_to_game_message::<ClientToServerMessage>(&compressed(&stored)).unwrap_err();
            assert!(
                error.to_string().contains("too large"),
                "{announced}: {error}"
            );
            let error = decode_stored::<ClientToServerMessage>(&stored).unwrap_err();
            assert!(error.to_string().contains("too large"), "{error}");
        }
    }

    #[test]
    fn a_payload_over_the_client_limit_is_rejected_by_the_client_decoder() {
        let mut stored = (MAX_CLIENT_MESSAGE_SIZE as u32 + 1).to_le_bytes().to_vec();
        stored.extend_from_slice(&[0x10, 0x00]);
        let payload = compressed(&stored);
        let error = payload_to_game_message_limited::<ClientToServerMessage>(
            &payload,
            MAX_CLIENT_MESSAGE_SIZE,
        )
        .unwrap_err();
        assert!(error.to_string().contains("too large"), "{error}");
        // The limit for what the server sends is larger: not rejected for its size
        let error = payload_to_game_message::<ClientToServerMessage>(&payload).unwrap_err();
        assert!(!error.to_string().contains("too large"), "{error}");

        // nor can an uncompressed one be larger than the limit
        let mut raw = vec![RAW];
        raw.resize(MAX_CLIENT_MESSAGE_SIZE + 2, 0);
        let error =
            payload_to_game_message_limited::<ClientToServerMessage>(&raw, MAX_CLIENT_MESSAGE_SIZE)
                .unwrap_err();
        assert!(error.to_string().contains("too large"), "{error}");
    }

    #[test]
    fn a_batch_of_inputs_far_above_any_real_one_fits_in_the_client_limit() {
        use crate::messages::{NetworkAction::*, PlayerFrameInput};
        let input = PlayerFrameInput {
            time_ms: u64::MAX,
            delta_ms: u64::MAX,
            inputs: [
                MoveForward,
                MoveRight,
                MoveBackward,
                MoveLeft,
                JumpOrFlyUp,
                SneakOrFlyDown,
                ToggleFlyMode,
                LeftClick,
                RightClick,
                Sprint,
            ]
            .into(),
            hotbar_slot: u32::MAX,
            ..Default::default()
        };
        let batch = ClientToServerMessage::PlayerInputs(vec![input; 2000]);
        let payload = game_message_to_payload(batch);
        assert!(payload_to_game_message_limited::<ClientToServerMessage>(
            &payload,
            MAX_CLIENT_MESSAGE_SIZE
        )
        .is_ok());
    }

    #[test]
    fn decoding_a_prefix_at_the_limit_is_not_rejected_for_its_size() {
        let mut stored = (MAX_DECOMPRESSED_MESSAGE_SIZE as u32)
            .to_le_bytes()
            .to_vec();
        stored.extend_from_slice(&[0x10, 0x00]);
        // The body is truncated, so decoding still fails, but not on the size check.
        let error =
            payload_to_game_message::<ClientToServerMessage>(&compressed(&stored)).unwrap_err();
        assert!(!error.to_string().contains("too large"), "{error}");
    }

    #[test]
    fn decoding_garbage_bytes_is_an_error() {
        // Last cases: valid lz4 framing around bytes that are not a valid message, and bytes
        // that are not one uncompressed.
        let valid_lz4_invalid_message =
            compressed(&lz4::block::compress(&[0xff; 8], None, true).unwrap());
        let garbage: [&[u8]; 5] = [
            &[1, 2, 3],
            &[0xde, 0xad, 0xbe, 0xef, 0x01, 0x02, 0x03, 0x04],
            &valid_lz4_invalid_message,
            &[RAW, 0xff, 0xff, 0xff],
            &[RAW],
        ];
        for bytes in garbage {
            assert!(
                payload_to_game_message::<ClientToServerMessage>(bytes).is_err(),
                "{bytes:?}"
            );
            assert!(
                payload_to_game_message::<ServerToClientMessage>(bytes).is_err(),
                "{bytes:?}"
            );
        }
    }
}
