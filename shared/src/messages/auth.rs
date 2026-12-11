use serde::{Deserialize, Serialize};

use super::{ClientToServerMessage, PlayerSpawnEvent, ServerToClientMessage};
use crate::players::skin::PlayerSkin;
use crate::world::{
    BiomeDef, DeclaredBody, SkyWell, Vault, WeatherKind, WorldGenSettings, WorldRules,
};

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct AuthRegisterRequest {
    pub username: String,
    /// The render distance the player asks for, in chunks.
    pub render_distance: u32,
    /// The skin the player chose, which the server checks (`PlayerSkin::validated`) and hands
    /// to the others with it.
    pub skin: PlayerSkin,
    /// Who the player is on the hub of the server, when the server asked for it
    /// (`ServerToClientMessage::AuthChallenge`) and the player has an account there. A server
    /// in offline mode ignores it.
    pub proof: Option<JoinProof>,
    /// Whether the client keeps the chunks of the servers it joins: it then tells a server that
    /// gives its world a key (`AuthRegisterResponse::world_cache`) which it holds
    /// (`ClientToServerMessage::CachedChunks`), and the server waits a moment for that before
    /// it sends any chunk.
    pub chunk_cache: bool,
}

/// A certificate of the hub and the signature of the device it names over the challenge of
/// the server (`rustcraft_protocol::identity::join_message`).
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
pub struct JoinProof {
    /// The bytes of the certificate, as the hub signed them.
    pub certificate: Vec<u8>,
    /// The signature of the hub over `certificate`: 64 bytes.
    pub certificate_signature: Vec<u8>,
    /// The address the player dialed, normalized (`rustcraft_protocol::normalize_address`):
    /// the signature covers it, and the server takes only its own addresses.
    pub address: String,
    /// The signature of the device key over the challenge and the address: 64 bytes.
    pub signature: Vec<u8>,
}

impl From<AuthRegisterRequest> for ClientToServerMessage {
    fn from(val: AuthRegisterRequest) -> Self {
        ClientToServerMessage::AuthRegisterRequest(val)
    }
}

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct AuthRegisterResponse {
    pub username: String,
    pub session_token: u64,
    pub tick: u64,
    pub timestamp_ms: u64,
    pub players: Vec<PlayerSpawnEvent>, // all players (including the new one)
    /// The largest render distance this server grants, in chunks.
    pub max_render_distance: u32,
    /// The seed of the world, its generation settings and its biomes, in the order of their
    /// ids, from which the client finds the biome of each column: its colours, what falls on
    /// it, and the name the debug overlay shows. The biomes of the mods of the server come with
    /// them, so the client needs none of their files.
    pub seed: u32,
    pub generation: WorldGenSettings,
    pub biomes: Vec<BiomeDef>,
    /// The chat commands and the places of `/locate` the mods of the server add.
    pub mod_names: crate::commands::ModNames,
    /// The weather at the time of the answer, which the client takes at once.
    pub weather: WeatherKind,
    /// Where the worldgen mods of the server lowered the surface, which the light of the
    /// client reads where the chunks above are not loaded.
    pub sky_wells: Vec<SkyWell>,
    /// The key under which a client keeps the chunks of this world: the same while the world
    /// is generated the same way, by the same server. None for a solo world, which is on the
    /// player's disk already.
    pub world_cache: Option<u64>,
    /// The modules and the packs the world has on (`crate::features`), which the client shows
    /// and hides its features by.
    #[serde(default)]
    pub active_features: crate::features::ActiveFeatures,
    /// The rules of the world at the time of the answer.
    #[serde(default)]
    pub rules: WorldRules,
    /// Where the world's weight fades with height, as the worldgen mods of the server declare
    /// it (the first that has one), which the client weighs its player by as the server does.
    #[serde(default)]
    pub vault: Option<Vault>,
    /// The bodies the worldgen mods of the server declare, in the order of their packs, which
    /// the client adds to the sky islets it draws from the seed.
    #[serde(default)]
    pub bodies: Vec<DeclaredBody>,
    /// The solar system over the world, as the worldgen mods of the server declare it (the first
    /// that has one).
    #[serde(default)]
    pub solar: Option<crate::world::Solar>,
}

impl From<AuthRegisterResponse> for ServerToClientMessage {
    fn from(val: AuthRegisterResponse) -> Self {
        ServerToClientMessage::AuthRegisterResponse(val)
    }
}

/// Longest username, in characters, once trimmed.
pub const MAX_USERNAME_LENGTH: usize = 32;

/// The username a server accepts for `requested`: trimmed, 1 to `MAX_USERNAME_LENGTH`
/// characters, no control character. `None` when it must be refused.
pub fn sanitize_username(requested: &str) -> Option<&str> {
    let name = requested.trim();
    let length = name.chars().count();
    let acceptable =
        (1..=MAX_USERNAME_LENGTH).contains(&length) && !name.chars().any(char::is_control);
    acceptable.then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames_are_trimmed_and_checked() {
        assert_eq!(sanitize_username("  Verif "), Some("Verif"));
        assert_eq!(sanitize_username("Player"), Some("Player"));
        assert_eq!(sanitize_username("éé"), Some("éé"));
        assert!(sanitize_username(&"x".repeat(MAX_USERNAME_LENGTH)).is_some());
        for refused in ["", "  \t", "a\nb", "a\0", "a\u{7f}"] {
            assert_eq!(sanitize_username(refused), None, "{refused:?}");
        }
        assert_eq!(
            sanitize_username(&"x".repeat(MAX_USERNAME_LENGTH + 1)),
            None
        );
    }
}
