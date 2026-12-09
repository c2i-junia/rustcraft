mod common;

use std::{path::Path, sync::Arc};

use axum::{body::Body, http::Response};
use common::TestHub;
use http_body_util::BodyExt;
use rustcraft_hub::{admin, config::RoleArg, router, update::Updates};
use serde_json::{json, Value};

const PASSWORD: &str = "correct horse battery staple";
const PEER: &str = "203.0.113.1:4000";

async fn body(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn new_account(hub: &TestHub, username: &str) -> String {
    let response = hub
        .send(
            "POST",
            "/v1/accounts",
            PEER,
            None,
            Some(json!({"username": username, "password": PASSWORD})),
        )
        .await;
    assert_eq!(response.status(), 201);
    body(response).await["session"].as_str().unwrap().to_owned()
}

/// A test hub with an update folder of its own, its `request/` made as the machine makes it.
async fn hub_with_updates() -> (TestHub, tempdir::Dir) {
    let mut hub = TestHub::start().await;
    let dir = tempdir::Dir::new();
    std::fs::create_dir(dir.path().join("request")).unwrap();
    hub.state.updates = Some(Arc::new(Updates::new(dir.path().to_owned())));
    hub.app = router(hub.state.clone());
    (hub, dir)
}

fn write_status(dir: &Path, status: Value) {
    std::fs::write(dir.join("status.json"), status.to_string()).unwrap();
}

#[tokio::test]
async fn a_hub_without_an_update_folder_does_not_update_itself() {
    let hub = TestHub::start().await;
    assert_eq!(hub.get("/v1/update").await.status(), 404);
    let token = new_account(&hub, "boss").await;
    admin::grant(&hub.state.db, "boss", RoleArg::Admin, None)
        .await
        .unwrap();
    let response = hub
        .send("POST", "/v1/update", PEER, Some(&token), None)
        .await;
    assert_eq!(response.status(), 404);
}

#[tokio::test]
async fn the_status_is_the_updater_s_file_and_idle_before_it_writes_one() {
    let (hub, dir) = hub_with_updates().await;
    let response = hub.get("/v1/update").await;
    assert_eq!(response.status(), 200);
    assert_eq!(body(response).await, json!({"state": "idle", "log": []}));
    write_status(
        dir.path(),
        json!({"state": "failed", "id": "ab", "step": "building", "error": "no", "log": ["x"]}),
    );
    let status = body(hub.get("/v1/update").await).await;
    assert_eq!(status["state"], "failed");
    assert_eq!(status["step"], "building");
}

#[tokio::test]
async fn only_an_admin_asks_for_an_update_and_one_at_a_time() {
    let (hub, dir) = hub_with_updates().await;
    let player = new_account(&hub, "player").await;
    let response = hub
        .send("POST", "/v1/update", PEER, Some(&player), None)
        .await;
    assert_eq!(response.status(), 403);
    assert_eq!(
        hub.send("POST", "/v1/update", PEER, None, None)
            .await
            .status(),
        401
    );
    assert!(!dir.path().join("request/update").exists());

    let boss = new_account(&hub, "boss").await;
    admin::grant(&hub.state.db, "boss", RoleArg::Admin, None)
        .await
        .unwrap();
    let response = hub
        .send("POST", "/v1/update", PEER, Some(&boss), None)
        .await;
    assert_eq!(response.status(), 202);
    let id = body(response).await["id"].as_str().unwrap().to_owned();
    assert_eq!(id.len(), 16);
    let request: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("request/update")).unwrap()).unwrap();
    assert_eq!(request, json!({"id": id}));

    // asked for and not picked up yet, then under way: refused both times
    let again = hub
        .send("POST", "/v1/update", PEER, Some(&boss), None)
        .await;
    assert_eq!(again.status(), 409);
    assert_eq!(body(again).await["error"], "update_running");
    std::fs::remove_file(dir.path().join("request/update")).unwrap();
    write_status(
        dir.path(),
        json!({"state": "running", "id": id, "step": "building"}),
    );
    let again = hub
        .send("POST", "/v1/update", PEER, Some(&boss), None)
        .await;
    assert_eq!(again.status(), 409);

    // once it has ended, another may be asked for
    write_status(dir.path(), json!({"state": "done", "id": id}));
    let next = hub
        .send("POST", "/v1/update", PEER, Some(&boss), None)
        .await;
    assert_eq!(next.status(), 202);

    let logged: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'hub_update_requested'")
            .fetch_one(&hub.state.db)
            .await
            .unwrap();
    assert_eq!(logged, 2);
}

/// The status of an updater under way that ran `steps`, the last one under way.
fn running(steps: &[&str]) -> Value {
    let steps: Vec<Value> = steps
        .iter()
        .enumerate()
        .map(|(at, step)| {
            let started_at = 1_000 + at as u64;
            if at + 1 < steps.len() {
                json!({"step": step, "started_at": started_at, "finished_at": started_at + 1})
            } else {
                json!({"step": step, "started_at": started_at})
            }
        })
        .collect();
    let step = steps.last().map(|step| step["step"].clone());
    json!({"state": "running", "step": step, "steps": steps})
}

#[tokio::test]
async fn worlds_start_while_an_update_builds_but_not_once_it_stops_them() {
    let (hub, dir) = hub_with_updates().await;
    let token = new_account(&hub, "host").await;
    admin::grant(&hub.state.db, "host", RoleArg::Host, Some(1))
        .await
        .unwrap();
    let created = hub
        .send(
            "POST",
            "/v1/realms",
            PEER,
            Some(&token),
            Some(json!({"name": "Ours"})),
        )
        .await;
    let id = body(created).await["id"].as_str().unwrap().to_owned();
    let start = format!("/v1/realms/{id}/start");

    // the worlds stopped and the hub about to restart: a world started now would run the old
    // image under the new hub
    write_status(
        dir.path(),
        running(&["fetching", "building", "saving_worlds", "restarting"]),
    );
    let refused = hub.send("POST", &start, PEER, Some(&token), None).await;
    assert_eq!(refused.status(), 503);
    assert_eq!(body(refused).await["error"], "updating");
    assert!(hub.agent.requests().is_empty());

    // the next update builds first, with the server open
    write_status(dir.path(), running(&["fetching", "building"]));
    let started = hub.send("POST", &start, PEER, Some(&token), None).await;
    assert_eq!(started.status(), 200);
}

/// A folder removed with the test.
mod tempdir {
    use std::path::{Path, PathBuf};

    pub struct Dir(PathBuf);

    impl Dir {
        pub fn new() -> Self {
            let path = std::env::temp_dir().join(format!("hub-update-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
