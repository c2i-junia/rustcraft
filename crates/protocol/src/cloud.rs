//! The worlds an account keeps on its hub (`/v1/cloud/worlds`): the JSON the game, the site and
//! the hub share. A world travels as one archive (the game's `client::cloud::archive`), which
//! the hub keeps as given, with the archive it replaced last as a backup.
//!
//! Each upload of a world makes its `revision` one more. A game uploads with the revision it
//! synced last (`base`), none for a world the hub does not keep yet: the hub refuses an upload
//! over another revision with [`crate::api::ErrorCode::CloudConflict`], and the player chooses
//! which copy to keep.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The longest name of a world in the cloud, in `char`s.
pub const MAX_NAME_LENGTH: usize = 64;
/// The largest archive a game reads back from a hub, whatever the hub's own limit.
pub const MAX_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;
/// The longest device name kept with an upload, in `char`s.
pub const MAX_DEVICE_LENGTH: usize = 64;

/// A world the hub keeps for an account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudWorld {
    /// The world's id, which the game keeps beside the world (`cloud.ron`), the same on every
    /// device.
    pub id: Uuid,
    /// The name of the world's folder on the device that uploaded it last.
    pub name: String,
    /// The bytes of the archive.
    pub size: u64,
    /// The SHA-256 of the archive, lowercase hex.
    pub fingerprint: String,
    /// The uploads of the world so far: 1 for the first.
    pub revision: u64,
    /// The game that uploaded it, as its `X-Rustcraft-Game` header told it.
    #[serde(default)]
    pub game_version: Option<String>,
    /// The device that uploaded it, as the game named it.
    #[serde(default)]
    pub device: Option<String>,
    /// Unix seconds.
    pub uploaded_at: u64,
    /// The archive before the last upload, which the hub keeps as a backup.
    #[serde(default)]
    pub backup: Option<CloudBackup>,
}

/// The archive a world had before its last upload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudBackup {
    pub size: u64,
    pub revision: u64,
    /// Unix seconds.
    pub uploaded_at: u64,
}

/// What the cloud of an account holds and may hold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudLimits {
    /// The largest archive of a world.
    pub max_world_bytes: u64,
    /// The most worlds.
    pub max_worlds: u32,
    /// The most bytes of all the archives, the backups included.
    pub max_total_bytes: u64,
    /// The bytes of all the archives now, the backups included.
    pub used_bytes: u64,
}

/// `GET /v1/cloud/worlds`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudWorldList {
    /// Last uploaded first.
    pub worlds: Vec<CloudWorld>,
    /// Whether this account may upload: only admins, for now.
    pub can_upload: bool,
    pub limits: CloudLimits,
}

/// The query of `PUT /v1/cloud/worlds/{id}`, whose body is the archive.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudUpload {
    pub name: String,
    /// The revision the game synced last; none for a world the hub does not keep yet.
    #[serde(default)]
    pub base: Option<u64>,
    /// Replaces whatever the hub keeps: the player chose this copy over the cloud's.
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub device: Option<String>,
}

impl CloudUpload {
    /// The query string, with its leading `?`, the name and the device percent-encoded.
    pub fn query(&self) -> String {
        let mut query = format!("?name={}", encode(&self.name));
        if let Some(base) = self.base {
            query.push_str(&format!("&base={base}"));
        }
        if self.force {
            query.push_str("&force=true");
        }
        if let Some(device) = &self.device {
            query.push_str(&format!("&device={}", encode(device)));
        }
        query
    }
}

/// `text` percent-encoded for a URL: all but the unreserved characters of RFC 3986.
pub fn encode(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_query_encodes_what_the_player_typed() {
        let query = CloudUpload {
            name: "my world & co/é".into(),
            base: Some(3),
            force: true,
            device: Some("pc de salon".into()),
        }
        .query();
        assert!(!query[1..].contains([' ', '/', '?']));
        assert!(query.starts_with("?name=my%20world%20%26%20co%2F%C3%A9"));
        assert!(query.contains("&base=3"));
        assert!(query.contains("&force=true"));
        assert!(query.contains("&device=pc%20de%20salon"));
        let first = CloudUpload {
            name: "w".into(),
            ..Default::default()
        }
        .query();
        assert!(!first.contains("base") && !first.contains("force"));
    }
}
