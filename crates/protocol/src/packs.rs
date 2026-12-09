//! The pack registry of the hub: the catalog of the packs (mods and resource packs) a game may
//! download, their ed25519 signatures, and what a realm reports of the packs it runs.
//!
//! As in [`crate::api`], keys are hex and signatures are base64 (standard alphabet, padded).

use std::collections::BTreeMap;

use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

/// The domain of a pack signature, so that it can never be taken for another signed message.
const SIGNING_PREFIX: &[u8] = b"rustcraft-pack-v1";

/// One pack of the catalog, as `GET /api/packs` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackCatalogEntry {
    pub id: String,
    pub version: String,
    pub category: String,
    pub name_en: String,
    pub name_fr: String,
    pub summary_en: String,
    pub summary_fr: String,
    /// The mod API version the pack needs, none for a pack without code.
    pub modapi: Option<String>,
    /// The SHA-256 of the archive, lowercase hex.
    pub sha256: String,
    pub size_bytes: u64,
    pub download_url: String,
    /// The ed25519 signature of [`PackCatalogEntry::signing_payload`], base64.
    pub signature: Option<String>,
}

/// The fields a signature covers: every field but the signature, in this order.
#[derive(Serialize)]
struct SignedFields<'a> {
    id: &'a str,
    version: &'a str,
    category: &'a str,
    name_en: &'a str,
    name_fr: &'a str,
    summary_en: &'a str,
    summary_fr: &'a str,
    modapi: Option<&'a str>,
    sha256: &'a str,
    size_bytes: u64,
    download_url: &'a str,
}

impl PackCatalogEntry {
    /// The exact bytes a signature covers: [`SIGNING_PREFIX`] then the `postcard` encoding of
    /// every field but `signature`. Postcard prefixes each string with its length, so no two
    /// entries share a payload.
    pub fn signing_payload(&self) -> Vec<u8> {
        let fields = SignedFields {
            id: &self.id,
            version: &self.version,
            category: &self.category,
            name_en: &self.name_en,
            name_fr: &self.name_fr,
            summary_en: &self.summary_en,
            summary_fr: &self.summary_fr,
            modapi: self.modapi.as_deref(),
            sha256: &self.sha256,
            size_bytes: self.size_bytes,
            download_url: &self.download_url,
        };
        let mut payload = SIGNING_PREFIX.to_vec();
        payload.extend(postcard::to_allocvec(&fields).expect("a pack entry always encodes"));
        payload
    }

    /// The signature of this entry by `key`, base64, to put in `signature`.
    pub fn sign_entry(&self, key: &SigningKey) -> String {
        STANDARD.encode(key.sign(&self.signing_payload()).to_bytes())
    }

    /// Whether `signature` is a valid signature of this entry by `key`; false when there is
    /// none or it is not 64 bytes of base64.
    pub fn verify_signature(&self, key: &VerifyingKey) -> bool {
        self.check_signature(key).is_ok()
    }

    /// As [`PackCatalogEntry::verify_signature`], with why it failed.
    pub fn check_signature(&self, key: &VerifyingKey) -> Result<(), PackSignatureError> {
        let text = self
            .signature
            .as_deref()
            .ok_or(PackSignatureError::Missing)?;
        let bytes: [u8; 64] = STANDARD
            .decode(text)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(PackSignatureError::Malformed)?;
        key.verify_strict(&self.signing_payload(), &Signature::from_bytes(&bytes))
            .map_err(|_| PackSignatureError::BadSignature)
    }
}

/// Why the signature of a pack entry was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackSignatureError {
    Missing,
    /// Not base64, or not 64 bytes.
    Malformed,
    BadSignature,
}

impl std::fmt::Display for PackSignatureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Missing => "the pack entry is not signed",
            Self::Malformed => "the pack signature is not 64 bytes of base64",
            Self::BadSignature => "the pack signature is wrong",
        })
    }
}

impl std::error::Error for PackSignatureError {}

/// `GET /api/packs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackCatalogResponse {
    pub packs: Vec<PackCatalogEntry>,
}

/// `POST /api/packs/verify`: whether `entry` is signed by `public_key` (hex).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackVerifyRequest {
    pub entry: PackCatalogEntry,
    pub public_key: String,
}

/// The answer to a [`PackVerifyRequest`]; `reason` says why when it is not valid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackVerifyResponse {
    pub valid: bool,
    pub reason: Option<String>,
}

/// A pack a realm runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealmPackInfo {
    pub id: String,
    pub version: String,
    pub sha256: Option<String>,
}

/// The packs a realm runs, and how many times each mod overran its time budget.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealmPacksReport {
    pub realm_id: String,
    pub packs: Vec<RealmPackInfo>,
    pub budget_overruns: BTreeMap<String, u32>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::OsRng;

    fn entry() -> PackCatalogEntry {
        PackCatalogEntry {
            id: "abyss".into(),
            version: "1.2.0".into(),
            category: "world".into(),
            name_en: "The Abyss".into(),
            name_fr: "L'Abysse".into(),
            summary_en: "A deep shaft.".into(),
            summary_fr: "Un puits profond.".into(),
            modapi: Some("2".into()),
            sha256: "ab".repeat(32),
            size_bytes: 123_456,
            download_url: "https://hub.example/packs/abyss-1.2.0.zip".into(),
            signature: None,
        }
    }

    fn signed(key: &SigningKey) -> PackCatalogEntry {
        let mut entry = entry();
        entry.signature = Some(entry.sign_entry(key));
        entry
    }

    #[test]
    fn a_signed_entry_verifies() {
        let key = SigningKey::generate(&mut OsRng);
        let entry = signed(&key);
        assert!(entry.verify_signature(&key.verifying_key()));
        assert_eq!(entry.check_signature(&key.verifying_key()), Ok(()));
    }

    #[test]
    fn the_signature_does_not_cover_itself() {
        let key = SigningKey::generate(&mut OsRng);
        let entry = signed(&key);
        let mut unsigned = entry.clone();
        unsigned.signature = None;
        assert_eq!(entry.signing_payload(), unsigned.signing_payload());
    }

    #[test]
    fn a_tampered_hash_is_refused() {
        let key = SigningKey::generate(&mut OsRng);
        let mut entry = signed(&key);
        entry.sha256 = "cd".repeat(32);
        assert_eq!(
            entry.check_signature(&key.verifying_key()),
            Err(PackSignatureError::BadSignature)
        );
    }

    #[test]
    fn a_tampered_version_is_refused() {
        let key = SigningKey::generate(&mut OsRng);
        let mut entry = signed(&key);
        entry.version = "1.2.1".into();
        assert!(!entry.verify_signature(&key.verifying_key()));
    }

    #[test]
    fn a_tampered_size_url_or_modapi_is_refused() {
        let other = SigningKey::generate(&mut OsRng).verifying_key();
        let signing = SigningKey::generate(&mut OsRng);
        let verifying = signing.verifying_key();
        let base = signed(&signing);
        let mut size = base.clone();
        size.size_bytes += 1;
        let mut url = base.clone();
        url.download_url.push('x');
        let mut modapi = base.clone();
        modapi.modapi = None;
        for tampered in [size, url, modapi] {
            assert!(!tampered.verify_signature(&verifying));
        }
        // another key
        assert!(!base.verify_signature(&other));
    }

    #[test]
    fn a_missing_or_malformed_signature_is_refused() {
        let key = SigningKey::generate(&mut OsRng).verifying_key();
        let mut entry = entry();
        assert_eq!(
            entry.check_signature(&key),
            Err(PackSignatureError::Missing)
        );
        entry.signature = Some("not base64!".into());
        assert_eq!(
            entry.check_signature(&key),
            Err(PackSignatureError::Malformed)
        );
        entry.signature = Some(STANDARD.encode([0u8; 12]));
        assert_eq!(
            entry.check_signature(&key),
            Err(PackSignatureError::Malformed)
        );
    }

    #[test]
    fn shifting_text_between_fields_changes_the_payload() {
        let mut a = entry();
        a.name_en = "ab".into();
        a.name_fr = "c".into();
        let mut b = entry();
        b.name_en = "a".into();
        b.name_fr = "bc".into();
        assert_ne!(a.signing_payload(), b.signing_payload());
    }

    #[test]
    fn the_types_round_trip_in_json_and_postcard() {
        let key = SigningKey::generate(&mut OsRng);
        let catalog = PackCatalogResponse {
            packs: vec![signed(&key), entry()],
        };
        let json = serde_json::to_string(&catalog).unwrap();
        assert_eq!(
            serde_json::from_str::<PackCatalogResponse>(&json).unwrap(),
            catalog
        );
        let bytes = postcard::to_allocvec(&catalog).unwrap();
        assert_eq!(
            postcard::from_bytes::<PackCatalogResponse>(&bytes).unwrap(),
            catalog
        );

        let request = PackVerifyRequest {
            entry: signed(&key),
            public_key: crate::identity::key_to_hex(&key.verifying_key().to_bytes()),
        };
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(
            serde_json::from_str::<PackVerifyRequest>(&json).unwrap(),
            request
        );

        let response = PackVerifyResponse {
            valid: false,
            reason: Some("nope".into()),
        };
        let json = serde_json::to_string(&response).unwrap();
        assert_eq!(
            serde_json::from_str::<PackVerifyResponse>(&json).unwrap(),
            response
        );

        let report = RealmPacksReport {
            realm_id: "realm-1".into(),
            packs: vec![RealmPackInfo {
                id: "abyss".into(),
                version: "1.2.0".into(),
                sha256: None,
            }],
            budget_overruns: BTreeMap::from([("abyss".into(), 3)]),
        };
        let json = serde_json::to_string(&report).unwrap();
        assert_eq!(
            serde_json::from_str::<RealmPacksReport>(&json).unwrap(),
            report
        );
        let bytes = postcard::to_allocvec(&report).unwrap();
        assert_eq!(
            postcard::from_bytes::<RealmPacksReport>(&bytes).unwrap(),
            report
        );
    }
}
