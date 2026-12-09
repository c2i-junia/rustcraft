mod common;

use axum::{body::Body, http::Response};
use common::TestHub;
use http_body_util::BodyExt;
use rustcraft_protocol::{
    api::{WellKnown, API_VERSION},
    identity::key_to_hex,
};

async fn json<T: serde::de::DeserializeOwned>(response: Response<Body>) -> T {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn the_well_known_document_lists_the_key_and_the_protocol_id() {
    let hub = TestHub::start().await;
    let response = hub.get("/.well-known/rustcraft-hub").await;
    assert_eq!(response.status(), 200);
    let document: WellKnown = json(response).await;
    assert_eq!(document.name, "Test hub");
    assert_eq!(document.url, "https://hub.example");
    assert_eq!(document.api_version, API_VERSION);
    assert_eq!(document.protocol_id, rustcraft_protocol::PROTOCOL_ID);
    assert_eq!(document.keys.len(), 1);
    assert_eq!(document.keys[0].id, 1);
    assert_eq!(
        document.keys[0].public_key,
        key_to_hex(&hub.state.signing_key.verifying_key().to_bytes())
    );
}

#[tokio::test]
async fn healthz_answers_while_the_database_does() {
    let hub = TestHub::start().await;
    assert_eq!(hub.get("/healthz").await.status(), 200);
}

/// The tables the migrations of `hub/migrations/` leave, read from their SQL in the order they
/// run: each `CREATE TABLE`, less each `DROP TABLE`, renamed by each `ALTER TABLE ... RENAME TO`.
fn tables_of_the_migrations() -> std::collections::BTreeSet<String> {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "sql"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no migration in {}", folder.display());
    let mut tables = std::collections::BTreeSet::new();
    for file in files {
        let sql = std::fs::read_to_string(&file).unwrap();
        // the words of the SQL, its comments left out
        let words: Vec<String> = sql
            .lines()
            .map(|line| line.split("--").next().unwrap_or(""))
            .flat_map(|line| line.split(|c: char| c.is_whitespace() || "(),;".contains(c)))
            .filter(|word| !word.is_empty())
            .map(|word| word.trim_matches('"').to_lowercase())
            .collect();
        let name_after = |at: usize| {
            let mut at = at;
            while matches!(
                words.get(at).map(String::as_str),
                Some("if" | "not" | "exists")
            ) {
                at += 1;
            }
            words.get(at).cloned().map(|name| (at, name))
        };
        for at in 0..words.len().saturating_sub(1) {
            if words[at + 1] != "table" {
                continue;
            }
            match words[at].as_str() {
                "create" => {
                    tables.insert(name_after(at + 2).unwrap().1);
                }
                "drop" => {
                    tables.remove(&name_after(at + 2).unwrap().1);
                }
                "alter" => {
                    let (name_at, name) = name_after(at + 2).unwrap();
                    if words.get(name_at + 1).map(String::as_str) == Some("rename")
                        && words.get(name_at + 2).map(String::as_str) == Some("to")
                    {
                        tables.remove(&name);
                        tables.insert(words[name_at + 3].clone());
                    }
                }
                _ => {}
            }
        }
    }
    tables
}

/// The bug: a migration that does not run, or a table made elsewhere than in a migration. The
/// tables are read from the migrations, not listed here: a new one changes nothing of the test.
#[tokio::test]
async fn the_migrations_create_the_tables_of_the_spec() {
    let hub = TestHub::start().await;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables \
         WHERE table_schema = 'public' AND table_name <> '_sqlx_migrations' ORDER BY 1",
    )
    .fetch_all(&hub.state.db)
    .await
    .unwrap();
    let expected = tables_of_the_migrations();
    // the accounts, at least: a reader of the SQL that finds nothing proves nothing
    assert!(expected.contains("accounts"), "{expected:?}");
    let tables: std::collections::BTreeSet<String> = tables.into_iter().collect();
    assert_eq!(tables, expected);
}

#[tokio::test]
async fn usernames_are_unique_whatever_their_case() {
    let hub = TestHub::start().await;
    let insert = |name: &'static str| {
        sqlx::query("INSERT INTO accounts (id, username, display_name) VALUES ($1, $2, $2)")
            .bind(uuid::Uuid::new_v4())
            .bind(name)
            .execute(&hub.state.db)
    };
    insert("Bob").await.unwrap();
    let error = insert("bob").await.unwrap_err();
    assert!(error
        .as_database_error()
        .is_some_and(|e| e.is_unique_violation()));
}

#[tokio::test]
async fn keys_and_hashes_must_be_32_bytes() {
    let hub = TestHub::start().await;
    let insert = sqlx::query("INSERT INTO signups (ip_key) VALUES ($1)");
    insert
        .bind(vec![0u8; 31])
        .execute(&hub.state.db)
        .await
        .unwrap_err();
    sqlx::query("INSERT INTO signups (ip_key) VALUES ($1)")
        .bind(vec![0u8; 32])
        .execute(&hub.state.db)
        .await
        .unwrap();
}
