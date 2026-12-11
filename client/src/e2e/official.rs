//! The official server, listed by default on the Multiplayer screen, against a stand-in for the
//! hub: Join opens the Account dialog for a player not logged in, else the hub is asked where the
//! lobby is until it started, and the session joins it as one of the official network; a refusal
//! of the hub is said on the error card, which leads back to the server list. A lobby in another
//! version offers an admin of a hub behind the game to update it, as a hosted world does.

use accesskit::Role;
use bevy::prelude::*;

use super::account::{client, logged_in_folder, logged_out_folder};
use super::connecting::spawn_dedicated_server;
use web_time::{Duration, Instant};

use super::harness::{Harness, Options, SCREEN, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use crate::account::test_hub::{Canned, TestHub};
use crate::i18n::tr;
use crate::network::prefetch::{OfficialPrefetch, PREPARE_AFTER};
use crate::network::session::{Hop, NetworkSession, SessionOrigin};
use crate::network::status::{ServerStatus, StatusProbe};
use crate::network::TargetServer;
use crate::state::GameState;
use crate::ui::menus::account::ACCOUNT_TITLE;
use crate::ui::menus::connect_error::TRY_AGAIN;
use crate::ui::menus::connecting::JOINING_NETWORK;
use crate::ui::menus::MenuState;
use crate::world::GraphicsSettings;

const ME: &str = r#"{"id":"00000000-0000-0000-0000-000000000001","username":"Steve","roles":[],"realm_quota":0,"created_at":1}"#;
const STARTING: &str = r#"{"lobby":"starting","games":[]}"#;
const OFFICIAL: &str = "Official server";

/// Opens the Multiplayer screen, where the official server is listed by default, and joins it.
fn join_official(h: &mut Harness) {
    h.click_when_ready(&L::lang("home.multiplayer"));
    h.join_server_card(OFFICIAL);
}

fn network_requests(hub: &TestHub) -> usize {
    hub.requests()
        .iter()
        .filter(|request| request.path == "/v1/network")
        .count()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_game_started_for_the_official_server_joins_it_without_a_click() {
    // `--official`, as the launcher starts it: logged out, the join asks for an account at once
    let options = Options {
        player_name: None,
        hub: Some("http://127.0.0.1:1".into()),
        official_at_start: true,
        ..Options::default()
    };
    let mut h = Harness::start(logged_out_folder(), options);
    // (its toast may be gone already: it shows from the first frame, before a slow start ends)
    h.wait_for(&L::role(Role::Dialog, ACCOUNT_TITLE), STARTUP);
    assert_eq!(h.game_state(), GameState::Menu);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_logged_out_player_is_asked_to_log_in_first() {
    let mut h = client(logged_out_folder(), "http://127.0.0.1:1");
    assert!(
        !h.is_visible(&L::role(Role::Button, OFFICIAL)),
        "not on the main menu"
    );
    join_official(&mut h);
    h.wait_for(&L::role(Role::Dialog, ACCOUNT_TITLE), SCREEN);
    assert!(h.is_visible(&L::text(tr("home.official_needs_account"))));
    assert_eq!(h.game_state(), GameState::Menu);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_official_server_waits_for_the_lobby_then_joins_it() {
    let lobby = spawn_dedicated_server("lobby", &[]);
    let ready = format!(
        r#"{{"lobby":{{"host":"127.0.0.1","port":{}}},"games":[]}}"#,
        lobby.port()
    );
    let hub = TestHub::routes(vec![
        ("GET", "/v1/me".into(), vec![Canned::ok(ME)]),
        (
            "GET",
            "/v1/network".into(),
            vec![Canned::ok(STARTING), Canned::ok(&ready)],
        ),
    ]);
    let mut h = client(logged_in_folder(&hub.url), &hub.url);
    join_official(&mut h);

    h.wait_for(&L::text(tr(JOINING_NETWORK)), SCREEN);
    assert!(h.is_visible(&L::text("Joining \"Official server\"")));
    h.wait_until("the lobby", SERVER, |world| {
        is_in(world, GameState::Game)
            && world.resource::<TargetServer>().address.map(|a| a.port()) == Some(lobby.port())
    });
    // asked again while the lobby started
    assert_eq!(network_requests(&hub), 2);
    for request in hub.requests() {
        assert_eq!(request.header("authorization"), Some("Bearer tok"));
    }
    let origin = h.world().resource::<SessionOrigin>().clone();
    assert_eq!(origin.name(), OFFICIAL);
    assert_eq!(origin.realm(), None);
    assert_eq!(
        origin.network(),
        Some(&NetworkSession {
            host: "127.0.0.1".into(),
            lobby: format!("127.0.0.1:{}", lobby.port()),
            hop: Hop::Opened,
        })
    );
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_full_network_is_said_on_the_error_card_which_leads_back_to_the_server_list() {
    let hub = TestHub::routes(vec![
        ("GET", "/v1/me".into(), vec![Canned::ok(ME)]),
        (
            "GET",
            "/v1/network".into(),
            vec![Canned::error(503, "no_free_slot", "No free slot.")],
        ),
    ]);
    let mut h = client(logged_in_folder(&hub.url), &hub.url);
    join_official(&mut h);

    h.wait_for(&L::text(tr("connect.network_failed")), SCREEN);
    assert!(h.is_visible(&L::text(tr("connect.network.no_free_slot"))));
    assert_eq!(h.menu_state(), MenuState::ConnectError);
    // Try again asks the hub again
    h.click(&L::role(Role::Button, tr(TRY_AGAIN)));
    h.wait_until("the hub asked again", SCREEN, |_| {
        network_requests(&hub) == 2
    });
    h.wait_for(&L::text(tr("connect.network_failed")), SCREEN);
    h.click(&L::role(Role::Button, tr("connect.back_servers")));
    h.wait_for(&L::role(Role::ListItem, OFFICIAL), SCREEN);
    assert_eq!(h.menu_state(), MenuState::Multi);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn an_admin_updates_a_hub_behind_the_game_from_the_official_server_then_joins_it_again() {
    use bevy::input::keyboard::KeyCode;
    use rustcraft_protocol::PROTOCOL_ID;

    const ADMIN: &str = r#"{"id":"00000000-0000-0000-0000-000000000001","username":"Steve","roles":["admin"],"realm_quota":0,"created_at":1}"#;
    let well_known = |protocol_id: u64| {
        Canned::ok(&format!(
            r#"{{"name":"Rustcraft","url":"https://hub.example","api_version":1,"keys":[],"protocol_id":{protocol_id}}}"#
        ))
    };
    let hub = TestHub::routes(vec![
        ("GET", "/v1/me".into(), vec![Canned::ok(ADMIN)]),
        (
            "GET",
            "/v1/network".into(),
            vec![Canned::ok(
                r#"{"lobby":{"host":"127.0.0.1","port":25007},"games":[]}"#,
            )],
        ),
        (
            "GET",
            "/.well-known/rustcraft-hub".into(),
            vec![well_known(PROTOCOL_ID - 1), well_known(PROTOCOL_ID)],
        ),
        (
            "GET",
            "/v1/update".into(),
            vec![
                Canned::ok(r#"{"state":"idle"}"#),
                Canned::ok(r#"{"state":"done","id":"u1","log":[]}"#),
            ],
        ),
        (
            "POST",
            "/v1/update".into(),
            vec![Canned {
                status: 202,
                body: r#"{"id":"u1"}"#.into(),
            }],
        ),
    ]);
    let mut h = client(logged_in_folder(&hub.url), &hub.url);
    // the lobby runs the hub's build, older than the game
    h.world_mut()
        .insert_resource(StatusProbe(|_| ServerStatus::Incompatible));
    join_official(&mut h);

    let incompatible = || L::role(Role::Dialog, "\"Official server\" runs another version");
    let update = || L::role(Role::Button, "Update the Hub").within(incompatible());
    h.wait_for(&incompatible(), SCREEN);
    h.wait_for(&update(), SCREEN);
    assert!(h.is_visible(&L::text("ADMIN").within(incompatible())));
    assert!(h.is_visible(&L::text("The Hub is behind your game.")));
    assert!(h.is_visible(&L::role(Role::Button, tr("connect.back_servers")).within(incompatible())));

    h.click(&update());
    let confirm = || L::role(Role::Dialog, "Update the Hub?");
    h.wait_for(&confirm(), SCREEN);
    h.click(&L::role(Role::Button, "Update now").within(confirm()));
    h.wait_until("the update under way", SCREEN, |world| {
        *world.resource::<State<MenuState>>().get() == MenuState::HubUpdate
    });
    assert!(hub
        .requests()
        .iter()
        .any(|request| request.method == "POST" && request.path == "/v1/update"));

    // done, and the hub now runs the game's version: Join asks it for the lobby again
    h.wait_for(
        &L::text("The Hub is up to date"),
        web_time::Duration::from_secs(15),
    );
    let join = L::role(Role::Button, "Join \"Official server\"");
    assert!(h.is_visible(&join));
    h.frames(1);
    assert_eq!(h.focus_label().as_deref(), Some("Join \"Official server\""));
    h.press(KeyCode::Enter);
    h.wait_until("the official server joined again", SCREEN, |_| {
        network_requests(&hub) == 2
    });
    assert!(h.world().resource::<SessionOrigin>().network().is_some());
}

/// A client with the game folder `folder`, logged in to `hub`, that prepares things in the
/// background (`GraphicsSettings::preload`).
fn preloading_client(folder: super::seed::GameFolder, hub: &str) -> Harness {
    let options = Options {
        player_name: None,
        hub: Some(hub.to_string()),
        preload: Some(true),
        ..Options::default()
    };
    let mut h = Harness::start(folder, options);
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h
}

/// Runs frames for `duration`, at least.
fn run_for(h: &mut Harness, duration: Duration) {
    let start = Instant::now();
    h.wait_until("time to pass", duration * 4, |_| {
        start.elapsed() >= duration
    });
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_join_prepared_behind_the_server_list_connects_without_asking_the_hub_again() {
    let lobby = spawn_dedicated_server("lobby", &[]);
    let ready = format!(
        r#"{{"lobby":{{"host":"127.0.0.1","port":{}}},"games":[]}}"#,
        lobby.port()
    );
    let hub = TestHub::routes(vec![
        ("GET", "/v1/me".into(), vec![Canned::ok(ME)]),
        ("GET", "/healthz".into(), vec![Canned::ok("\"ok\"")]),
        ("GET", "/v1/network".into(), vec![Canned::ok(&ready)]),
    ]);
    let mut h = preloading_client(logged_in_folder(&hub.url), &hub.url);
    // the launch opened the connection to the hub
    h.wait_until("the hub warmed", SCREEN, |_| {
        hub.requests()
            .iter()
            .any(|request| request.path == "/healthz")
    });
    h.click_when_ready(&L::lang("home.multiplayer"));
    // the official server is selected, as it is by default
    h.wait_until("the join prepared", SERVER, |world| {
        world.resource::<OfficialPrefetch>().ready().is_some()
    });
    assert_eq!(network_requests(&hub), 1);

    h.join_server_card(OFFICIAL);
    h.wait_until("the lobby", SERVER, |world| {
        is_in(world, GameState::Game)
            && world.resource::<TargetServer>().address.map(|a| a.port()) == Some(lobby.port())
    });
    // the hub was not asked again
    assert_eq!(network_requests(&hub), 1);
    assert_eq!(
        h.world().resource::<SessionOrigin>().network(),
        Some(&NetworkSession {
            host: "127.0.0.1".into(),
            lobby: format!("127.0.0.1:{}", lobby.port()),
            hop: Hop::Opened,
        })
    );
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn nothing_is_prepared_for_another_server_or_without_preload() {
    let hub = TestHub::routes(vec![
        ("GET", "/v1/me".into(), vec![Canned::ok(ME)]),
        ("GET", "/healthz".into(), vec![Canned::ok("\"ok\"")]),
        ("GET", "/v1/network".into(), vec![Canned::ok(STARTING)]),
    ]);
    // another server first, selected when the screen opens
    let folder = logged_in_folder(&hub.url).with_servers(&[
        ("Nearby", "127.0.0.1:1"),
        (OFFICIAL, crate::ui::menus::servers::OFFICIAL_ADDRESS),
    ]);
    let mut h = preloading_client(folder, &hub.url);
    h.click_when_ready(&L::lang("home.multiplayer"));
    h.wait_for(&L::role(Role::ListItem, OFFICIAL), SCREEN);
    run_for(&mut h, PREPARE_AFTER * 2);
    assert_eq!(network_requests(&hub), 0, "prepared for another server");

    // the official server selected, without preload
    h.world_mut().resource_mut::<GraphicsSettings>().preload = false;
    h.click(&L::role(Role::ListItem, OFFICIAL));
    run_for(&mut h, PREPARE_AFTER * 2);
    assert_eq!(network_requests(&hub), 0, "prepared without preload");

    // preload on again: the join is prepared
    h.world_mut().resource_mut::<GraphicsSettings>().preload = true;
    h.wait_until("the hub asked", SERVER, |_| network_requests(&hub) == 1);
    // and dropped once preload is off
    h.world_mut().resource_mut::<GraphicsSettings>().preload = false;
    h.frames(1);
    assert!(h.world().resource::<OfficialPrefetch>().is_idle());
}
