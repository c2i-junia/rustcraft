//! The pack registry: the catalog of the packs (mods and resource packs) the games may download,
//! and the check of a pack entry's signature (`rustcraft_protocol::packs`).
//!
//! The catalog is held in memory for now ([`PackRegistry`]): it needs no migration, and a store
//! in the database can later take its place behind the same methods.

use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
};

use axum::{
    extract::{FromRef, Path, State},
    routing::{get, post},
    Json, Router,
};
use ed25519_dalek::VerifyingKey;
use rustcraft_protocol::{
    api::ErrorCode,
    identity::key_from_hex,
    packs::{PackCatalogEntry, PackCatalogResponse, PackVerifyRequest, PackVerifyResponse},
};

use crate::{error::AppError, routes::ApiJson, AppState};

/// The packs of the catalog, by id: one version of each.
#[derive(Debug, Default)]
pub struct PackRegistry {
    packs: RwLock<BTreeMap<String, PackCatalogEntry>>,
}

impl PackRegistry {
    /// Adds `entry`, or replaces the entry of the same id.
    pub fn register(&self, entry: PackCatalogEntry) {
        self.packs
            .write()
            .expect("the pack registry is never poisoned")
            .insert(entry.id.clone(), entry);
    }

    /// Every entry, by id.
    pub fn list(&self) -> Vec<PackCatalogEntry> {
        self.packs
            .read()
            .expect("the pack registry is never poisoned")
            .values()
            .cloned()
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<PackCatalogEntry> {
        self.packs
            .read()
            .expect("the pack registry is never poisoned")
            .get(id)
            .cloned()
    }

    /// Removes the entry of `id`; whether there was one.
    pub fn remove(&self, id: &str) -> bool {
        self.packs
            .write()
            .expect("the pack registry is never poisoned")
            .remove(id)
            .is_some()
    }
}

impl FromRef<AppState> for Arc<PackRegistry> {
    fn from_ref(state: &AppState) -> Self {
        state.packs.clone()
    }
}

/// The routes of the registry, for any state that holds one: [`AppState`] in the hub, the
/// registry alone in the tests.
pub fn routes<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<PackRegistry>: FromRef<S>,
{
    Router::new()
        .route("/api/packs", get(catalog))
        .route("/api/packs/verify", post(verify_route))
        .route("/api/packs/{id}", get(pack))
}

/// `GET /api/packs`.
async fn catalog(State(registry): State<Arc<PackRegistry>>) -> Json<PackCatalogResponse> {
    Json(PackCatalogResponse {
        packs: registry.list(),
    })
}

/// `GET /api/packs/{id}`: 404 when there is no such pack.
async fn pack(
    State(registry): State<Arc<PackRegistry>>,
    Path(id): Path<String>,
) -> Result<Json<PackCatalogEntry>, AppError> {
    registry
        .get(&id)
        .map(Json)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "There is no such pack."))
}

/// `POST /api/packs/verify`.
async fn verify_route(ApiJson(request): ApiJson<PackVerifyRequest>) -> Json<PackVerifyResponse> {
    Json(verify(&request))
}

/// Whether `request.entry` is signed by `request.public_key`, and why not.
pub fn verify(request: &PackVerifyRequest) -> PackVerifyResponse {
    let refused = |reason: String| PackVerifyResponse {
        valid: false,
        reason: Some(reason),
    };
    let Some(key) =
        key_from_hex(&request.public_key).and_then(|bytes| VerifyingKey::from_bytes(&bytes).ok())
    else {
        return refused("the public key is not an Ed25519 key of 64 hex characters".into());
    };
    match request.entry.check_signature(&key) {
        Ok(()) => PackVerifyResponse {
            valid: true,
            reason: None,
        },
        Err(error) => refused(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{header::CONTENT_TYPE, Request, StatusCode},
    };
    use ed25519_dalek::SigningKey;
    use http_body_util::BodyExt;
    use rand::rngs::OsRng;
    use rustcraft_protocol::identity::key_to_hex;
    use tower::ServiceExt;

    fn entry(id: &str, version: &str) -> PackCatalogEntry {
        PackCatalogEntry {
            id: id.into(),
            version: version.into(),
            category: "world".into(),
            name_en: "A pack".into(),
            name_fr: "Un pack".into(),
            summary_en: "Summary.".into(),
            summary_fr: "Résumé.".into(),
            modapi: Some("2".into()),
            sha256: "ab".repeat(32),
            size_bytes: 42,
            download_url: format!("https://hub.example/packs/{id}-{version}.zip"),
            signature: None,
        }
    }

    fn signed(key: &SigningKey, id: &str) -> PackCatalogEntry {
        let mut entry = entry(id, "1.0.0");
        entry.signature = Some(entry.sign_entry(key));
        entry
    }

    #[test]
    fn the_registry_registers_replaces_lists_and_removes() {
        let registry = PackRegistry::default();
        assert!(registry.list().is_empty());
        registry.register(entry("zeta", "1.0.0"));
        registry.register(entry("abyss", "1.0.0"));
        registry.register(entry("abyss", "1.1.0"));
        let ids: Vec<_> = registry
            .list()
            .into_iter()
            .map(|entry| (entry.id, entry.version))
            .collect();
        assert_eq!(
            ids,
            [
                ("abyss".to_owned(), "1.1.0".to_owned()),
                ("zeta".to_owned(), "1.0.0".to_owned())
            ]
        );
        assert_eq!(registry.get("abyss").unwrap().version, "1.1.0");
        assert!(registry.get("nothing").is_none());
        assert!(registry.remove("abyss"));
        assert!(!registry.remove("abyss"));
        assert!(registry.get("abyss").is_none());
    }

    #[test]
    fn verify_accepts_a_good_signature_and_tells_why_it_refuses() {
        let key = SigningKey::generate(&mut OsRng);
        let public_key = key_to_hex(&key.verifying_key().to_bytes());
        let good = PackVerifyRequest {
            entry: signed(&key, "abyss"),
            public_key: public_key.clone(),
        };
        assert_eq!(
            verify(&good),
            PackVerifyResponse {
                valid: true,
                reason: None
            }
        );

        let mut tampered = good.clone();
        tampered.entry.sha256 = "cd".repeat(32);
        let answer = verify(&tampered);
        assert!(!answer.valid);
        assert!(answer.reason.is_some());

        let mut unsigned = good.clone();
        unsigned.entry.signature = None;
        assert!(!verify(&unsigned).valid);

        let mut bad_key = good;
        bad_key.public_key = "zz".into();
        assert!(!verify(&bad_key).valid);
    }

    async fn send(app: Router, request: Request<Body>) -> (StatusCode, serde_json::Value) {
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn app(registry: &Arc<PackRegistry>) -> Router {
        routes::<Arc<PackRegistry>>().with_state(registry.clone())
    }

    #[tokio::test]
    async fn the_routes_list_get_and_verify() {
        let key = SigningKey::generate(&mut OsRng);
        let registry = Arc::new(PackRegistry::default());
        registry.register(signed(&key, "abyss"));

        let get = |uri: &str| Request::get(uri).body(Body::empty()).unwrap();
        let (status, body) = send(app(&registry), get("/api/packs")).await;
        assert_eq!(status, StatusCode::OK);
        let catalog: PackCatalogResponse = serde_json::from_value(body).unwrap();
        assert_eq!(catalog.packs, registry.list());

        let (status, body) = send(app(&registry), get("/api/packs/abyss")).await;
        assert_eq!(status, StatusCode::OK);
        let entry: PackCatalogEntry = serde_json::from_value(body).unwrap();
        assert_eq!(entry, registry.get("abyss").unwrap());

        let (status, body) = send(app(&registry), get("/api/packs/nothing")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"], "not_found");

        let request = PackVerifyRequest {
            entry,
            public_key: key_to_hex(&key.verifying_key().to_bytes()),
        };
        let post = Request::post("/api/packs/verify")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&request).unwrap()))
            .unwrap();
        let (status, body) = send(app(&registry), post).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, serde_json::json!({"valid": true, "reason": null}));

        let post = Request::post("/api/packs/verify")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let (status, body) = send(app(&registry), post).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"], "invalid_request");
    }
}
