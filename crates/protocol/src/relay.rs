//! The relay of the hub, which lets friends join a world opened from solo when neither side can
//! take a connection in (both behind a carrier's NAT). The host's game and each guest's game run
//! a bridge that talks UDP to the relay; the netcode packets of the game cross it unchanged, so
//! the game's protocol does not know about it.
//!
//! A relay packet is a header of [`HEADER_BYTES`] and a payload: the token of the session (16
//! random bytes the hub handed out), the [`PacketKind`], then for [`PacketKind::Data`] one
//! netcode packet as it is, of 1 to [`MAX_PAYLOAD_BYTES`]. The other kinds carry no payload.
//! A guest's packets carry its guest token both ways: the relay forwards them to the host as
//! they are, and the host's bridge tells its guests apart by it.
//!
//! A bridge that can punch a direct path to its peer says so with [`PacketKind::Candidates`];
//! the relay answers with [`PacketKind::Peer`], and the two bridges then talk straight to each
//! other where their NATs let them, the relay kept as the way back (`punch`, which tells how).
//! A relay or a bridge of before drops these kinds, as [`Packet::decode`] drops a kind it does
//! not know, and the game goes on through the relay.
//!
//! A hosting code is [`CODE_LENGTH`] characters of [`CODE_ALPHABET`], shown as `XXX-XXX`
//! ([`format_code`]); [`parse_code`] takes it with or without the dash, in any case.

pub mod bridge;
pub mod punch;

use std::{
    fmt,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The bytes of a relay token.
pub const TOKEN_BYTES: usize = 16;
/// The token and the kind.
pub const HEADER_BYTES: usize = TOKEN_BYTES + 1;
/// The largest netcode packet: renetcode's `NETCODE_MAX_PACKET_BYTES`.
pub const MAX_PAYLOAD_BYTES: usize = 1400;
/// The largest relay packet.
pub const MAX_PACKET_BYTES: usize = HEADER_BYTES + MAX_PAYLOAD_BYTES;

/// How often a bridge sends a [`PacketKind::Hello`] to keep its session, and its NAT mapping,
/// alive.
pub const HELLO_INTERVAL_SECS: u64 = 10;
/// How long the relay keeps a session whose host sent no `Hello`, or a guest that sent nothing.
pub const IDLE_TIMEOUT_SECS: u64 = 60;

/// A token of the relay: the host's of a session, or one of its guests'. In JSON, the hex of
/// its 16 bytes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelayToken(pub [u8; TOKEN_BYTES]);

impl RelayToken {
    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    pub fn from_hex(text: &str) -> Option<Self> {
        let mut bytes = [0; TOKEN_BYTES];
        hex::decode_to_slice(text, &mut bytes).ok()?;
        Some(Self(bytes))
    }
}

/// Never prints the token, which is a secret.
impl fmt::Debug for RelayToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RelayToken(..)")
    }
}

impl Serialize for RelayToken {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for RelayToken {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_hex(&text)
            .ok_or_else(|| serde::de::Error::custom("a relay token is 32 hex characters"))
    }
}

/// What a relay packet is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketKind {
    /// A netcode packet, the payload.
    Data = 0,
    /// A keepalive: the host's tells the relay where it is (every [`HELLO_INTERVAL_SECS`]); the
    /// relay answers every `Hello` it accepts with one, so a bridge knows its token works.
    Hello = 1,
    /// The end: of a guest (from the guest, or the host sending it to a guest), or of the whole
    /// session (from the host with its own token, or from the relay).
    Close = 2,
    /// From a bridge to the relay, with its own token: it can punch, and where it is on its own
    /// network ([`Candidates`], [`encode_candidates`]).
    Candidates = 3,
    /// From the relay to a bridge, with the guest token of the pair: where the other side may be
    /// reached, and the id of their punches ([`PeerInfo`], [`encode_peer`]).
    Peer = 4,
    /// Straight from a bridge to its peer, the token the punch id: a probe of a direct path, or
    /// its keepalive. No payload.
    Punch = 5,
    /// The answer to a [`PacketKind::Punch`], to where it came from. No payload.
    PunchAck = 6,
}

impl PacketKind {
    fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Data),
            1 => Some(Self::Hello),
            2 => Some(Self::Close),
            3 => Some(Self::Candidates),
            4 => Some(Self::Peer),
            5 => Some(Self::Punch),
            6 => Some(Self::PunchAck),
            _ => None,
        }
    }
}

/// A relay packet read from a datagram, its payload borrowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet<'a> {
    pub token: RelayToken,
    pub kind: PacketKind,
    /// Empty but for [`PacketKind::Data`].
    pub payload: &'a [u8],
}

impl<'a> Packet<'a> {
    pub fn data(token: RelayToken, payload: &'a [u8]) -> Self {
        Self {
            token,
            kind: PacketKind::Data,
            payload,
        }
    }

    /// A packet whose payload is not a netcode one: [`PacketKind::Candidates`] or
    /// [`PacketKind::Peer`].
    pub fn with_payload(token: RelayToken, kind: PacketKind, payload: &'a [u8]) -> Self {
        Self {
            token,
            kind,
            payload,
        }
    }

    /// A `Hello`, a `Close`, a `Punch` or a `PunchAck`.
    pub fn control(token: RelayToken, kind: PacketKind) -> Self {
        Self {
            token,
            kind,
            payload: &[],
        }
    }

    /// The packet in `bytes`, or nothing when it is not a well-formed one: shorter than the
    /// header, of an unknown kind, `Data` without a payload or with one over
    /// [`MAX_PAYLOAD_BYTES`], another kind with one.
    pub fn decode(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() < HEADER_BYTES || bytes.len() > MAX_PACKET_BYTES {
            return None;
        }
        let token = RelayToken(bytes[..TOKEN_BYTES].try_into().unwrap());
        let kind = PacketKind::from_byte(bytes[TOKEN_BYTES])?;
        let payload = &bytes[HEADER_BYTES..];
        well_formed(kind, payload.len()).then_some(Self {
            token,
            kind,
            payload,
        })
    }

    /// Writes the packet at the start of `out` and answers its length, or nothing when it does
    /// not fit or is not well-formed (as [`Packet::decode`] would refuse it).
    pub fn encode_into(&self, out: &mut [u8]) -> Option<usize> {
        let len = HEADER_BYTES + self.payload.len();
        if !well_formed(self.kind, self.payload.len()) || out.len() < len {
            return None;
        }
        out[..TOKEN_BYTES].copy_from_slice(&self.token.0);
        out[TOKEN_BYTES] = self.kind as u8;
        out[HEADER_BYTES..len].copy_from_slice(self.payload);
        Some(len)
    }

    /// The packet as a new buffer, or nothing when it is not well-formed.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let mut out = vec![0; HEADER_BYTES + self.payload.len()];
        self.encode_into(&mut out)?;
        Some(out)
    }
}

/// Whether a payload of `len` bytes fits a packet of `kind`.
fn well_formed(kind: PacketKind, len: usize) -> bool {
    match kind {
        PacketKind::Data => (1..=MAX_PAYLOAD_BYTES).contains(&len),
        PacketKind::Candidates | PacketKind::Peer => (1..=MAX_RENDEZVOUS_BYTES).contains(&len),
        PacketKind::Hello | PacketKind::Close | PacketKind::Punch | PacketKind::PunchAck => {
            len == 0
        }
    }
}

/// The version of the payloads of [`PacketKind::Candidates`] and [`PacketKind::Peer`], their
/// first byte. A side that reads another version ignores the packet, which leaves the pair on
/// the relay: a newer bridge or relay never breaks an older one.
pub const RENDEZVOUS_VERSION: u8 = 1;
/// The addresses a [`Candidates`] holds at most.
pub const MAX_CANDIDATES: usize = 4;
/// An address in a payload: its IPv4 and its port, big-endian.
const ADDRESS_BYTES: usize = 6;
/// The bytes of an account in a `Peer`.
const ACCOUNT_BYTES: usize = 16;
/// The largest payload of a `Candidates` or a `Peer`: version, punch id, count, addresses, and
/// the guest's account in the host's `Peer`.
pub const MAX_RENDEZVOUS_BYTES: usize =
    1 + TOKEN_BYTES + 1 + MAX_CANDIDATES * ADDRESS_BYTES + ACCOUNT_BYTES;

/// Where a bridge may be reached, the most likely first: IPv4 only, as the relay.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Candidates {
    len: u8,
    addresses: [SocketAddrV4; MAX_CANDIDATES],
}

impl Default for Candidates {
    fn default() -> Self {
        Self {
            len: 0,
            addresses: [SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0); MAX_CANDIDATES],
        }
    }
}

/// Never prints the addresses, which say where a player is.
impl fmt::Debug for Candidates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Candidates({})", self.len)
    }
}

impl Candidates {
    /// The addresses of `addresses` that are IPv4, not unspecified, not of port 0 and not
    /// already in, up to [`MAX_CANDIDATES`].
    pub fn of(addresses: impl IntoIterator<Item = SocketAddr>) -> Self {
        let mut candidates = Self::default();
        for address in addresses {
            candidates.push(address);
        }
        candidates
    }

    /// Adds `address` when it is a usable IPv4 address, not in yet, and there is room.
    pub fn push(&mut self, address: SocketAddr) -> bool {
        let SocketAddr::V4(address) = address else {
            return false;
        };
        let usable = !address.ip().is_unspecified() && address.port() != 0;
        let full = usize::from(self.len) >= MAX_CANDIDATES;
        if !usable || full || self.iter().any(|known| known == SocketAddr::V4(address)) {
            return false;
        }
        self.addresses[usize::from(self.len)] = address;
        self.len += 1;
        true
    }

    pub fn iter(&self) -> impl Iterator<Item = SocketAddr> + '_ {
        self.addresses[..usize::from(self.len)]
            .iter()
            .map(|&address| SocketAddr::V4(address))
    }

    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.push(self.len);
        for address in &self.addresses[..usize::from(self.len)] {
            out.extend_from_slice(&address.ip().octets());
            out.extend_from_slice(&address.port().to_be_bytes());
        }
    }

    /// The addresses at the start of `bytes` and the bytes after them, nothing when they are
    /// cut, too many or not usable.
    fn read(bytes: &[u8]) -> Option<(Self, &[u8])> {
        let (&count, rest) = bytes.split_first()?;
        let count = usize::from(count);
        if count > MAX_CANDIDATES || rest.len() < count * ADDRESS_BYTES {
            return None;
        }
        let (addresses, rest) = rest.split_at(count * ADDRESS_BYTES);
        let mut candidates = Self::default();
        for chunk in addresses.as_chunks::<ADDRESS_BYTES>().0 {
            let ip = Ipv4Addr::new(chunk[0], chunk[1], chunk[2], chunk[3]);
            let port = u16::from_be_bytes([chunk[4], chunk[5]]);
            if !candidates.push(SocketAddr::from((ip, port))) {
                return None;
            }
        }
        Some((candidates, rest))
    }
}

/// The payload of a [`PacketKind::Candidates`]: where the bridge is on its own network.
pub fn encode_candidates(candidates: &Candidates) -> Vec<u8> {
    let mut out = vec![RENDEZVOUS_VERSION];
    candidates.write(&mut out);
    out
}

/// The candidates of a [`PacketKind::Candidates`] payload, nothing for another version or a
/// malformed one.
pub fn decode_candidates(payload: &[u8]) -> Option<Candidates> {
    let (&version, rest) = payload.split_first()?;
    (version == RENDEZVOUS_VERSION).then_some(())?;
    match Candidates::read(rest)? {
        (candidates, []) => Some(candidates),
        _ => None,
    }
}

/// What the relay tells each side of a pair: the id their punches carry, and where the other
/// side may be reached, first where the relay sees it from. The host's also names the guest's
/// account, so that its game tells which friend is direct; the guest's names none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerInfo {
    pub punch: RelayToken,
    pub candidates: Candidates,
    pub account: Option<uuid::Uuid>,
}

/// The payload of a [`PacketKind::Peer`].
pub fn encode_peer(peer: &PeerInfo) -> Vec<u8> {
    let mut out = vec![RENDEZVOUS_VERSION];
    out.extend_from_slice(&peer.punch.0);
    peer.candidates.write(&mut out);
    if let Some(account) = peer.account {
        out.extend_from_slice(account.as_bytes());
    }
    out
}

/// The peer of a [`PacketKind::Peer`] payload, nothing for another version or a malformed one.
pub fn decode_peer(payload: &[u8]) -> Option<PeerInfo> {
    let (&version, rest) = payload.split_first()?;
    (version == RENDEZVOUS_VERSION && rest.len() > TOKEN_BYTES).then_some(())?;
    let (punch, rest) = rest.split_at(TOKEN_BYTES);
    let (candidates, rest) = Candidates::read(rest)?;
    let account = match rest.len() {
        0 => None,
        ACCOUNT_BYTES => Some(uuid::Uuid::from_bytes(rest.try_into().unwrap())),
        _ => return None,
    };
    Some(PeerInfo {
        punch: RelayToken(punch.try_into().unwrap()),
        candidates,
        account,
    })
}

/// The characters of a hosting code: digits and capitals without 0, O, 1, I and L, which are
/// read one for another.
pub const CODE_ALPHABET: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
/// The characters of a hosting code, the dash not counted.
pub const CODE_LENGTH: usize = 6;

/// The code as the hub stores it (6 characters of [`CODE_ALPHABET`]) from what a player typed:
/// with or without the dash, in any case, spaces around ignored. Nothing when it is not a code.
pub fn parse_code(text: &str) -> Option<String> {
    let code: String = text
        .trim()
        .chars()
        .filter(|&c| c != '-' && c != ' ')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let valid = code.len() == CODE_LENGTH && code.bytes().all(|byte| CODE_ALPHABET.contains(&byte));
    valid.then_some(code)
}

/// A code as players see it: `XXX-XXX`.
pub fn format_code(code: &str) -> String {
    match code.split_at_checked(CODE_LENGTH / 2) {
        Some((first, second)) => format!("{first}-{second}"),
        None => code.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(byte: u8) -> RelayToken {
        RelayToken([byte; TOKEN_BYTES])
    }

    #[test]
    fn a_data_packet_reads_back_as_it_was_written() {
        let payload = [9u8; 300];
        let bytes = Packet::data(token(7), &payload).encode().unwrap();
        assert_eq!(bytes.len(), HEADER_BYTES + 300);
        assert_eq!(&bytes[..TOKEN_BYTES], &[7; TOKEN_BYTES]);
        assert_eq!(bytes[TOKEN_BYTES], 0);
        let packet = Packet::decode(&bytes).unwrap();
        assert_eq!(packet, Packet::data(token(7), &payload));
    }

    #[test]
    fn control_packets_are_the_header_alone() {
        for (kind, byte) in [(PacketKind::Hello, 1), (PacketKind::Close, 2)] {
            let bytes = Packet::control(token(3), kind).encode().unwrap();
            assert_eq!(bytes.len(), HEADER_BYTES);
            assert_eq!(bytes[TOKEN_BYTES], byte);
            assert_eq!(
                Packet::decode(&bytes).unwrap(),
                Packet::control(token(3), kind)
            );
        }
    }

    #[test]
    fn malformed_packets_are_refused() {
        let hello = Packet::control(token(1), PacketKind::Hello)
            .encode()
            .unwrap();
        assert_eq!(Packet::decode(&hello[..HEADER_BYTES - 1]), None, "short");
        assert_eq!(Packet::decode(&[]), None);
        let mut unknown = hello.clone();
        unknown[TOKEN_BYTES] = 7;
        assert_eq!(Packet::decode(&unknown), None, "unknown kind");
        let mut empty_data = hello.clone();
        empty_data[TOKEN_BYTES] = 0;
        assert_eq!(Packet::decode(&empty_data), None, "data without payload");
        let mut hello_with_payload = hello.clone();
        hello_with_payload.push(1);
        assert_eq!(Packet::decode(&hello_with_payload), None);
        let largest = vec![5u8; MAX_PAYLOAD_BYTES];
        let mut bytes = Packet::data(token(1), &largest).encode().unwrap();
        assert_eq!(bytes.len(), MAX_PACKET_BYTES);
        assert!(Packet::decode(&bytes).is_some());
        bytes.push(5);
        assert_eq!(Packet::decode(&bytes), None, "over the largest");
        assert_eq!(Packet::data(token(1), &bytes).encode(), None);
        assert_eq!(Packet::data(token(1), &[]).encode(), None);
    }

    fn address(text: &str) -> SocketAddr {
        text.parse().unwrap()
    }

    #[test]
    fn the_rendezvous_payloads_read_back_as_they_were_written() {
        let candidates = Candidates::of([address("192.168.1.20:4000"), address("10.0.0.2:4001")]);
        let payload = encode_candidates(&candidates);
        assert!(payload.len() <= MAX_RENDEZVOUS_BYTES);
        assert_eq!(decode_candidates(&payload), Some(candidates));
        let packet = Packet::with_payload(token(1), PacketKind::Candidates, &payload);
        let bytes = packet.encode().unwrap();
        assert_eq!(Packet::decode(&bytes), Some(packet));

        let peer = PeerInfo {
            punch: token(9),
            candidates,
            account: Some(uuid::Uuid::from_u128(5)),
        };
        let payload = encode_peer(&peer);
        assert_eq!(decode_peer(&payload), Some(peer));
        let full = Candidates::of((0..10).map(|i| address(&format!("10.0.0.{i}:{}", 5000 + i))));
        let payload = encode_peer(&PeerInfo {
            punch: token(1),
            candidates: full,
            account: Some(uuid::Uuid::from_u128(5)),
        });
        assert_eq!(full.len(), MAX_CANDIDATES, "the rest is left out");
        assert!(Packet::with_payload(token(1), PacketKind::Peer, &payload)
            .encode()
            .is_some());
    }

    #[test]
    fn another_version_or_a_broken_payload_is_ignored() {
        let candidates = Candidates::of([address("192.168.1.20:4000")]);
        let mut payload = encode_candidates(&candidates);
        payload[0] = RENDEZVOUS_VERSION + 1;
        assert_eq!(decode_candidates(&payload), None, "a later version");
        let payload = encode_candidates(&candidates);
        assert_eq!(
            decode_candidates(&payload[..payload.len() - 1]),
            None,
            "cut"
        );
        let mut longer = payload.clone();
        longer.push(0);
        assert_eq!(decode_candidates(&longer), None);
        let peer = encode_peer(&PeerInfo {
            punch: token(2),
            candidates,
            account: None,
        });
        assert_eq!(decode_peer(&peer[..TOKEN_BYTES]), None);
        let mut odd = peer.clone();
        odd.push(1);
        assert_eq!(decode_peer(&odd), None, "an account is 16 bytes or none");
        // an unusable address is never a candidate
        assert!(Candidates::of([address("0.0.0.0:4000"), address("10.0.0.1:0")]).is_empty());
        assert!(Candidates::of([address("[::1]:4000")]).is_empty());
        // the punches carry nothing
        assert!(Packet::with_payload(token(1), PacketKind::Punch, &[1])
            .encode()
            .is_none());
    }

    #[test]
    fn candidates_never_print_an_address() {
        let candidates = Candidates::of([address("192.168.1.20:4000")]);
        assert!(!format!("{candidates:?}").contains("192"));
    }

    #[test]
    fn encoding_into_a_buffer_too_small_fails() {
        let mut out = [0u8; HEADER_BYTES + 3];
        assert_eq!(
            Packet::data(token(2), &[1, 2, 3]).encode_into(&mut out),
            Some(20)
        );
        assert_eq!(
            Packet::data(token(2), &[1, 2, 3, 4]).encode_into(&mut out),
            None
        );
    }

    #[cfg(feature = "netcode")]
    #[test]
    fn the_payload_takes_the_largest_netcode_packet() {
        assert_eq!(MAX_PAYLOAD_BYTES, renetcode::NETCODE_MAX_PACKET_BYTES);
    }

    #[test]
    fn a_token_is_hex_in_json_and_hidden_in_debug() {
        let token = RelayToken(*b"0123456789abcdef");
        let json = serde_json::to_value(token).unwrap();
        assert_eq!(json, "30313233343536373839616263646566");
        assert_eq!(serde_json::from_value::<RelayToken>(json).unwrap(), token);
        assert!(serde_json::from_value::<RelayToken>("abcd".into()).is_err());
        assert_eq!(format!("{token:?}"), "RelayToken(..)");
    }

    #[test]
    fn a_code_is_read_with_or_without_its_dash_in_any_case() {
        assert_eq!(parse_code("ABC-234").as_deref(), Some("ABC234"));
        assert_eq!(parse_code(" abc234 ").as_deref(), Some("ABC234"));
        assert_eq!(parse_code("abc 234").as_deref(), Some("ABC234"));
        assert_eq!(parse_code("ABC23"), None, "short");
        assert_eq!(parse_code("ABC2345"), None, "long");
        assert_eq!(parse_code("ABO-234"), None, "O is not in the alphabet");
        assert_eq!(parse_code("AB1-234"), None, "1 is not in the alphabet");
        assert_eq!(parse_code("ÀBC-234"), None);
        assert_eq!(format_code("ABC234"), "ABC-234");
    }

    #[test]
    fn the_alphabet_has_no_ambiguous_character() {
        for c in b"01OIL" {
            assert!(!CODE_ALPHABET.contains(c));
        }
        let mut sorted = CODE_ALPHABET.to_vec();
        sorted.dedup();
        assert_eq!(sorted.len(), CODE_ALPHABET.len());
    }
}
