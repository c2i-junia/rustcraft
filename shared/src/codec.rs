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

/// The chunks of a `WorldUpdate` on the wire, by position, each written as it holds its cells
/// (`Chunk::held_cells`), for `#[serde(with = "wire_chunks")]`: one cell for a chunk of a single
/// kind, else its palette and the byte of each position's kind, copied as they are, and read
/// back into a chunk that holds that palette.
///
/// The runs a chunk is serialized as elsewhere (`impl Serialize for Chunk`, in the chunk files
/// and its `content_hash`) cost a look at each of its 4096 cells to write them, and to read them
/// a vector of 4096 cells filled from them and a palette built anew cell by cell: some tens of
/// microseconds a chunk, on the server's tick and on the client's decoding threads, against a
/// copy of 4 KiB here, which lz4 shrinks about as well.
///
/// A chunk of more kinds than a palette holds, which holds each cell, is written as its runs, as
/// elsewhere. So is every chunk in a human-readable format.
pub mod wire_chunks {
    use std::collections::HashMap;
    use std::fmt;

    use bevy::math::IVec3;
    use serde::de::{self, MapAccess, Visitor};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::world::{BlockData, Chunk, HeldCells};
    use crate::CHUNK_SIZE;

    /// Cells of a chunk.
    const VOLUME: usize = (CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE) as usize;

    /// A chunk as written: the order of the variants is that of the wire, append only.
    #[derive(Serialize)]
    enum Written<'a> {
        Uniform(Option<BlockData>),
        Paletted(&'a [Option<BlockData>], Bytes<'a>),
        Runs(&'a Chunk),
    }

    /// A chunk as read: `Written`, owned. The indices are read on the stack, then copied once
    /// into the chunk's own allocation: boxing them would allocate once more for each chunk.
    #[derive(Deserialize)]
    #[allow(clippy::large_enum_variant)]
    enum Read {
        Uniform(Option<BlockData>),
        Paletted(Vec<Option<BlockData>>, Indices),
        Runs(Chunk),
    }

    /// Bytes written at once, with their length, rather than as a sequence of numbers.
    struct Bytes<'a>(&'a [u8]);

    impl Serialize for Bytes<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_bytes(self.0)
        }
    }

    /// The kind of each position of a chunk, read as bytes: exactly one per position.
    struct Indices([u8; VOLUME]);

    impl<'de> Deserialize<'de> for Indices {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct IndicesVisitor;

            impl Visitor<'_> for IndicesVisitor {
                type Value = Indices;

                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    write!(f, "{VOLUME} bytes")
                }

                fn visit_bytes<E: de::Error>(self, bytes: &[u8]) -> Result<Indices, E> {
                    let indices = bytes
                        .try_into()
                        .map_err(|_| E::invalid_length(bytes.len(), &self))?;
                    Ok(Indices(indices))
                }
            }

            deserializer.deserialize_bytes(IndicesVisitor)
        }
    }

    impl Read {
        fn into_chunk<E: de::Error>(self) -> Result<Chunk, E> {
            match self {
                Read::Uniform(cell) => Ok(Chunk::uniform_of(cell)),
                Read::Paletted(palette, Indices(indices)) => {
                    let kinds = palette.len();
                    Chunk::from_palette(palette, &indices).ok_or_else(|| {
                        E::custom(format!("a palette of {kinds} kinds, or an index past it"))
                    })
                }
                Read::Runs(chunk) => Ok(chunk),
            }
        }
    }

    /// A chunk written as it holds its cells.
    struct WireChunk<'a>(&'a Chunk);

    impl Serialize for WireChunk<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            match self.0.held_cells() {
                HeldCells::Uniform(cell) => Written::Uniform(cell),
                HeldCells::Paletted { palette, indices } => {
                    Written::Paletted(palette, Bytes(indices))
                }
                HeldCells::Cells(_) => Written::Runs(self.0),
            }
            .serialize(serializer)
        }
    }

    /// A chunk read as written by `WireChunk`.
    struct ReadChunk(Chunk);

    impl<'de> Deserialize<'de> for ReadChunk {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            Read::deserialize(deserializer)?.into_chunk().map(ReadChunk)
        }
    }

    pub fn serialize<S: Serializer>(
        chunks: &HashMap<IVec3, Chunk>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            return chunks.serialize(serializer);
        }
        serializer.collect_map(chunks.iter().map(|(pos, chunk)| (pos, WireChunk(chunk))))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<HashMap<IVec3, Chunk>, D::Error> {
        if deserializer.is_human_readable() {
            return HashMap::deserialize(deserializer);
        }

        struct ChunksVisitor;

        impl<'de> Visitor<'de> for ChunksVisitor {
            type Value = HashMap<IVec3, Chunk>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("chunks by position")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                // The announced length comes from the network: a few thousand at most, each a
                // few bytes at least
                let mut chunks = HashMap::with_capacity(map.size_hint().unwrap_or(0).min(4096));
                while let Some((pos, ReadChunk(chunk))) = map.next_entry::<IVec3, ReadChunk>()? {
                    chunks.insert(pos, chunk);
                }
                Ok(chunks)
            }
        }

        deserializer.deserialize_map(ChunksVisitor)
    }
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
                last_ack_tick: 123_450,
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

    mod wire_chunks {
        use super::super::wire_chunks;
        use crate::messages::{ServerToClientMessage, WorldUpdate};
        use crate::world::{BlockData, BlockDirection, BlockId, Chunk, HeldCells};
        use crate::{game_message_to_payload, payload_to_game_message, CHUNK_SIZE};
        use bevy::math::IVec3;
        use std::collections::HashMap;

        fn block(id: BlockId) -> BlockData {
            BlockData::new(id, BlockDirection::Front)
        }

        /// The local position of the cell `index`, as `Chunk::index` orders them.
        fn local(index: usize) -> IVec3 {
            let index = index as i32;
            IVec3::new(
                index / (CHUNK_SIZE * CHUNK_SIZE),
                index / CHUNK_SIZE % CHUNK_SIZE,
                index % CHUNK_SIZE,
            )
        }

        /// One of 512 kinds of blocks, told apart by their state.
        fn kind(i: usize) -> BlockData {
            let id = if i < 256 {
                BlockId::Stone
            } else {
                BlockId::Dirt
            };
            BlockData {
                breaking_progress: (i % 256) as u8,
                level: (i % 7) as u8,
                ..BlockData::new(id, BlockDirection::Left)
            }
        }

        fn layered() -> Chunk {
            let mut chunk = Chunk::new();
            for index in 0..4096 {
                let pos = local(index);
                match pos.y {
                    0..4 => chunk.set(pos, block(BlockId::Stone)),
                    4..7 => chunk.set(pos, block(BlockId::Dirt)),
                    7 => chunk.set(pos, block(BlockId::Grass)),
                    _ => {}
                }
            }
            chunk.set(
                IVec3::new(3, 8, 3),
                BlockData {
                    breaking_progress: 4,
                    level: 2,
                    ..BlockData::new(BlockId::Water, BlockDirection::Right)
                },
            );
            chunk
        }

        fn wide() -> Chunk {
            let mut chunk = Chunk::new();
            for i in 0..300 {
                chunk.set(local(i * 13), kind(i));
            }
            chunk
        }

        fn every_way_held() -> Vec<(&'static str, Chunk)> {
            let mut few = Chunk::new();
            few.set(IVec3::ZERO, block(BlockId::Bedrock));
            // air and 255 kinds of blocks
            let mut full = Chunk::new();
            for i in 0..255 {
                full.set(local(i * 16), kind(i));
            }
            assert!(
                matches!(full.held_cells(), HeldCells::Paletted { palette, .. } if palette.len() == 256)
            );
            // Of a palette, but every position back to air
            let mut emptied = Chunk::new();
            emptied.set(IVec3::ONE, block(BlockId::Glass));
            emptied.remove(IVec3::ONE);
            vec![
                ("air", Chunk::new()),
                ("stone", Chunk::filled(block(BlockId::Stone))),
                ("one block", few),
                ("layered", layered()),
                ("a full palette", full),
                ("more kinds than a palette", wide()),
                ("emptied", emptied),
            ]
        }

        fn round_trip(chunks: HashMap<IVec3, Chunk>) -> HashMap<IVec3, Chunk> {
            let payload =
                game_message_to_payload(ServerToClientMessage::WorldUpdate(WorldUpdate {
                    tick: 7,
                    generation: 0,
                    time: 9,
                    new_map: chunks,
                    mobs: HashMap::new(),
                }));
            match payload_to_game_message::<ServerToClientMessage>(&payload).unwrap() {
                ServerToClientMessage::WorldUpdate(update) => {
                    assert_eq!((update.tick, update.time), (7, 9));
                    update.new_map
                }
                other => panic!("unexpected variant: {other:?}"),
            }
        }

        #[test]
        fn chunks_round_trip_however_they_hold_their_cells() {
            let chunks: HashMap<IVec3, Chunk> = every_way_held()
                .into_iter()
                .enumerate()
                .map(|(i, (_, chunk))| (IVec3::new(i as i32, -3, 2), chunk))
                .collect();
            let read = round_trip(chunks.clone());
            assert_eq!(read.len(), chunks.len());
            for (pos, chunk) in &chunks {
                let back = &read[pos];
                assert_eq!(back, chunk, "{pos}");
                assert_eq!(back.content_hash(), chunk.content_hash(), "{pos}");
                assert_eq!(
                    back.iter().collect::<Vec<_>>(),
                    chunk.iter().collect::<Vec<_>>()
                );
            }
        }

        #[test]
        fn a_chunk_is_read_back_held_as_it_was_or_as_one_cell() {
            for (name, chunk) in every_way_held() {
                let read = round_trip([(IVec3::ZERO, chunk.clone())].into())
                    .remove(&IVec3::ZERO)
                    .unwrap();
                match (chunk.held_cells(), read.held_cells()) {
                    (HeldCells::Uniform(a), HeldCells::Uniform(b)) => assert_eq!(a, b, "{name}"),
                    (
                        HeldCells::Paletted { palette, indices },
                        HeldCells::Paletted {
                            palette: read_palette,
                            indices: read_indices,
                        },
                    ) => {
                        assert_eq!(palette, read_palette, "{name}: the same palette");
                        assert_eq!(indices, read_indices, "{name}");
                    }
                    // a palette whose positions are all of one kind
                    (HeldCells::Paletted { .. }, HeldCells::Uniform(cell)) => {
                        assert_eq!(name, "emptied");
                        assert_eq!(cell, None);
                    }
                    (HeldCells::Cells(_), HeldCells::Cells(_)) => {}
                    _ => panic!("{name}: held another way"),
                }
            }
        }

        #[test]
        fn a_message_of_terrain_on_the_wire_is_no_larger_than_its_runs() {
            let terrain: Vec<(IVec3, Chunk)> = (0..32)
                .map(|i| (IVec3::new(i, 0, 0), hilly(i as usize)))
                .collect();
            let wire = game_message_to_payload(ServerToClientMessage::WorldUpdate(WorldUpdate {
                new_map: terrain.iter().cloned().collect(),
                ..Default::default()
            }))
            .len();
            let runs = game_message_to_payload(&terrain).len();
            println!("32 chunks of terrain: {wire} bytes on the wire, {runs} as runs");
            assert!(wire <= runs, "{wire} against {runs}");
        }

        /// A chunk of hills: stone, dirt and grass up to a height that changes from a column to
        /// the next, water in the hollows, and ores scattered in the stone.
        fn hilly(seed: usize) -> Chunk {
            let mut chunk = Chunk::new();
            for index in 0..4096 {
                let pos = local(index);
                let height = 6 + ((pos.x * 7 + pos.z * 3 + seed as i32) % 9);
                let scatter = (index + seed * 977).wrapping_mul(2_654_435_761) % 4096;
                let id = match pos.y {
                    y if y < height - 3 && scatter < 60 => Some(BlockId::CoalOre),
                    y if y < height - 3 => Some(BlockId::Stone),
                    y if y < height => Some(BlockId::Dirt),
                    y if y == height => Some(BlockId::Grass),
                    y if y <= 10 => Some(BlockId::Water),
                    _ => None,
                };
                if let Some(id) = id {
                    chunk.set(pos, block(id));
                }
            }
            chunk
        }

        /// The bytes of a map of one chunk at the origin, of the variant `variant` of the wire,
        /// whose fields `body` writes.
        fn forged(variant: u32, body: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
            use bincode::Options;
            let options = bincode::options();
            let mut bytes = options.serialize(&1u64).unwrap();
            bytes.extend(options.serialize(&IVec3::ZERO).unwrap());
            bytes.extend(options.serialize(&variant).unwrap());
            body(&mut bytes);
            bytes
        }

        fn read(bytes: &[u8]) -> Result<HashMap<IVec3, Chunk>, bincode::Error> {
            wire_chunks::deserialize(&mut bincode::Deserializer::from_slice(
                bytes,
                bincode::options(),
            ))
        }

        #[test]
        fn the_forged_bytes_are_those_of_a_chunk_when_valid() {
            use bincode::Options;
            let options = bincode::options();
            let bytes = forged(1, |bytes| {
                bytes.extend(
                    options
                        .serialize(&vec![None, Some(block(BlockId::Stone))])
                        .unwrap(),
                );
                let mut indices = vec![0u8; 4096];
                indices[5] = 1;
                bytes.extend(options.serialize(&serde_bytes_of(&indices)).unwrap());
            });
            let chunk = &read(&bytes).unwrap()[&IVec3::ZERO];
            assert_eq!(chunk.iter().count(), 1);
            assert_eq!(chunk.get(local(5)), Some(&block(BlockId::Stone)));
        }

        /// `indices` as bytes, as `wire_chunks` writes them.
        fn serde_bytes_of(indices: &[u8]) -> impl serde::Serialize + '_ {
            struct AsBytes<'a>(&'a [u8]);
            impl serde::Serialize for AsBytes<'_> {
                fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                    s.serialize_bytes(self.0)
                }
            }
            AsBytes(indices)
        }

        #[test]
        fn a_palette_that_does_not_make_a_chunk_is_rejected() {
            use bincode::Options;
            let options = bincode::options();
            let stone = Some(block(BlockId::Stone));
            let cases: Vec<(&str, Vec<Option<BlockData>>, Vec<u8>)> = vec![
                ("no kind", vec![], vec![0; 4096]),
                ("an index past the palette", vec![None, stone], {
                    let mut indices = vec![0; 4096];
                    indices[4095] = 2;
                    indices
                }),
                ("too few indices", vec![None, stone], vec![1; 4095]),
                ("too many indices", vec![None, stone], vec![1; 4097]),
                ("too many kinds", vec![stone; 257], vec![0; 4096]),
            ];
            for (name, palette, indices) in cases {
                let bytes = forged(1, |bytes| {
                    bytes.extend(options.serialize(&palette).unwrap());
                    bytes.extend(options.serialize(&serde_bytes_of(&indices)).unwrap());
                });
                assert!(read(&bytes).is_err(), "{name}");
            }
            for runs in [
                vec![],
                vec![(4095u16, stone)],
                vec![(4095, stone), (2, None)],
            ] {
                let bytes = forged(2, |bytes| {
                    bytes.extend(options.serialize(&runs).unwrap());
                });
                assert!(read(&bytes).is_err(), "{runs:?}");
            }
            assert!(read(&forged(3, |_| {})).is_err(), "an unknown variant");
            let truncated = forged(1, |bytes| {
                bytes.extend(options.serialize(&vec![None, stone]).unwrap());
                bytes.extend(options.serialize(&4096u64).unwrap());
                bytes.extend([0; 100]);
            });
            assert!(read(&truncated).is_err(), "truncated");
        }

        #[test]
        fn a_human_readable_format_writes_the_chunks_as_elsewhere() {
            #[derive(serde::Serialize, serde::Deserialize)]
            struct Map(#[serde(with = "wire_chunks")] HashMap<IVec3, Chunk>);
            let chunks: HashMap<IVec3, Chunk> = [(IVec3::X, layered())].into();
            let text = ron::ser::to_string(&Map(chunks.clone())).unwrap();
            assert_eq!(ron::de::from_str::<Map>(&text).unwrap().0, chunks);
        }

        /// Encoding and decoding 32 chunks of hills (`hilly`) as runs and on the wire: run in
        /// release with `--ignored --nocapture`.
        #[test]
        #[ignore = "benchmark: run it in release with --ignored"]
        fn bench_wire_chunks() {
            use std::hint::black_box;
            use std::time::Instant;
            let chunks: Vec<(IVec3, Chunk)> = (0..32)
                .map(|i| (IVec3::new(i as i32, 0, 0), hilly(i)))
                .collect();
            let message = || {
                ServerToClientMessage::WorldUpdate(WorldUpdate {
                    new_map: chunks.iter().cloned().collect(),
                    ..Default::default()
                })
            };
            let as_runs: Vec<(IVec3, Chunk)> = chunks.clone();
            let time = |f: &mut dyn FnMut()| {
                let start = Instant::now();
                for _ in 0..200 {
                    f();
                }
                start.elapsed().as_secs_f64() * 1e6 / 200.0
            };
            let wire = game_message_to_payload(message());
            let runs = game_message_to_payload(&as_runs);
            let encode_wire = time(&mut || {
                black_box(game_message_to_payload(message()));
            });
            let encode_runs = time(&mut || {
                black_box(game_message_to_payload(&as_runs));
            });
            let decode_wire = time(&mut || {
                black_box(payload_to_game_message::<ServerToClientMessage>(&wire).unwrap());
            });
            let decode_runs = time(&mut || {
                black_box(payload_to_game_message::<Vec<(IVec3, Chunk)>>(&runs).unwrap());
            });
            println!(
                "32 chunks: on the wire {} bytes, encoded in {encode_wire:.1} µs, decoded in \
                 {decode_wire:.1} µs; as runs {} bytes, {encode_runs:.1} µs, {decode_runs:.1} µs",
                wire.len(),
                runs.len()
            );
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
