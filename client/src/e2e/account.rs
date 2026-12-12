//! The Account dialog of the main menu, against a stand-in for the hub.

use accesskit::Role;
use bevy::clipboard::Clipboard;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui::InteractionDisabled;

use super::game::slot;
use super::harness::{Harness, Options, SCREEN, SERVER, STARTUP};
use super::helpers::ctrl;
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::account::file::{unix_now, AccountFile};
use crate::account::test_hub::{Canned, TestHub};
use crate::account::Account;
use crate::constants::ACCOUNT_PATH;
use crate::network::solo_player::solo_player_id;
use crate::network::CurrentPlayerProfile;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::menus::account::AfterLogIn;
use crate::ui::menus::account::{ACCOUNT_TITLE, RECOVERY_CODE_TITLE, RECOVER_TITLE};
use crate::ui::menus::skins::SKINS_TITLE;
use crate::ui::menus::MenuState;
use crate::ui::widgets::dialog::DialogPanel;
use rustcraft_protocol::api::AccountSummary;
use rustcraft_protocol::identity::player_id;
use shared::players::Player;
use shared::world::ItemId;
use uuid::Uuid;

const SESSION: &str = r#"{"account":{"id":"00000000-0000-0000-0000-000000000001","username":"Steve"},"session":"tok"}"#;
const CREATED: &str = r#"{"account":{"id":"00000000-0000-0000-0000-000000000001","username":"Steve"},"session":"tok","recovery_code":"RCV-7K2QF-M9XWA-4HTPE"}"#;
const ME: &str = r#"{"id":"00000000-0000-0000-0000-000000000001","username":"Steve","roles":[],"realm_quota":0,"created_at":1}"#;
const PASSWORD: &str = "correct horse battery";
/// In 2100: a certificate that needs no renewal.
const FAR: u64 = 4_102_444_800;

fn certificate_json() -> String {
    format!(
        r#"{{"certificate":"AQID","signature":"{}==","expires_at":{FAR}}}"#,
        "A".repeat(86)
    )
}

/// A client given no name, on the hub at `hub`.
pub(super) fn client(folder: GameFolder, hub: &str) -> Harness {
    let options = Options {
        player_name: None,
        hub: Some(hub.to_string()),
        ..Options::default()
    };
    let mut h = Harness::start(folder, options);
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h
}

/// The label of the name button of a player without an account: Log in.
const LOGGED_OUT: &str = "account.log_in";

/// A folder of a player without an account, as on a first launch.
pub(super) fn logged_out_folder() -> GameFolder {
    GameFolder::new()
}

/// A folder of a player logged in as Steve to `hub`, with a certificate that needs no renewal.
pub(super) fn logged_in_folder(hub: &str) -> GameFolder {
    let folder = GameFolder::new();
    let summary = AccountSummary {
        id: Uuid::from_u128(1),
        username: "Steve".into(),
    };
    let mut file = AccountFile::new(hub, &summary, "tok".into());
    file.certificate = Some("AQID".into());
    file.signature = Some(format!("{}==", "A".repeat(86)));
    file.expires_at = Some(FAR);
    file.save(&folder.path().join(ACCOUNT_PATH)).unwrap();
    folder
}

fn dialog(title: &str) -> L {
    L::role(Role::Dialog, title)
}

fn button(label: &str, title: &str) -> L {
    L::role(Role::Button, label).within(dialog(title))
}

/// Checks the panel of the dialog titled `title` against the golden `name`: the panel alone, not
/// the main menu behind it nor the rest of the screen.
#[track_caller]
fn golden(h: &mut Harness, title: &str, name: &str) {
    h.hold_the_main_menu_still();
    h.assert_screenshot_of(&L::marker::<DialogPanel>().within(dialog(title)), name);
}

/// Opens the Account dialog from the name button, labelled `name` (a name, or a key).
#[track_caller]
fn open_account(h: &mut Harness, name: &str) {
    h.click(&L::role(Role::Button, name));
    h.wait_for(&dialog(ACCOUNT_TITLE), SCREEN);
    h.frames(2);
}

/// Types `username` and `password` in the log-in form, the focus being on its first field.
fn fill_in(h: &mut Harness, username: &str, password: &str) {
    h.type_text(username);
    h.press(KeyCode::Tab);
    h.type_text(password);
    h.frames(2);
}

fn value_of_field(h: &mut Harness, label: &str) -> String {
    let field = h.get(&L::role(Role::TextInput, label));
    h.world()
        .get::<EditableText>(field)
        .unwrap()
        .value()
        .to_string()
}

fn account(h: &Harness) -> Account {
    h.world().resource::<Account>().clone()
}

/// Runs frames until the hub has received `count` requests.
#[track_caller]
fn wait_for_requests(h: &mut Harness, hub: &TestHub, count: usize) {
    h.wait_until("the requests to the hub", SCREEN, |_| {
        hub.requests().len() >= count
    });
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn logging_in_makes_the_account_the_player_and_asks_for_a_certificate() {
    let hub = TestHub::start(vec![Canned::ok(SESSION), Canned::ok(&certificate_json())]);
    let mut h = client(logged_out_folder(), &hub.url);
    open_account(&mut h, LOGGED_OUT);
    golden(&mut h, ACCOUNT_TITLE, "account_login");
    let log_in = h.get(&button("Log in", ACCOUNT_TITLE));
    assert!(h.world().get::<InteractionDisabled>(log_in).is_some());
    assert!(h
        .find(&L::role(Role::TextInput, "Confirm password"))
        .is_empty());

    h.type_text("Steve");
    h.press(KeyCode::Tab);
    h.type_text(PASSWORD);
    h.frames(3);
    // the field keeps the password and the screen shows bullets
    assert_eq!(value_of_field(&mut h, "Password"), PASSWORD);
    assert!(h.is_visible(&L::text(&"•".repeat(PASSWORD.chars().count()))));
    assert!(h.world().get::<InteractionDisabled>(log_in).is_none());
    h.press(KeyCode::Enter);

    h.wait_for(&L::role(Role::Button, "Steve"), SCREEN);
    assert!(!h.is_visible(&dialog(ACCOUNT_TITLE)));
    assert_eq!(h.world().resource::<CurrentPlayerProfile>().name, "Steve");
    let Account::LoggedIn(file) = account(&h) else {
        panic!("not logged in");
    };
    assert_eq!(file.username, "Steve");
    assert_eq!(file.hub, hub.url);
    let saved = AccountFile::load(&h.folder().join(ACCOUNT_PATH))
        .unwrap()
        .unwrap();
    assert_eq!(saved.session, "tok");
    // a certificate is asked at once
    wait_for_requests(&mut h, &hub, 2);
    let requests = hub.requests();
    assert_eq!(requests[0].path, "/v1/sessions");
    assert!(requests[0].body.contains(PASSWORD));
    assert_eq!(requests[1].path, "/v1/certificates");
    assert_eq!(requests[1].header("authorization"), Some("Bearer tok"));
    h.wait_until("the certificate", SCREEN, |world| {
        matches!(world.resource::<Account>(), Account::LoggedIn(file) if file.expires_at == Some(FAR))
    });
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn copying_or_cutting_a_password_leaves_the_clipboard_alone() {
    let mut h = client(logged_out_folder(), "http://127.0.0.1:1");
    open_account(&mut h, LOGGED_OUT);
    let sentinel = "not the password";
    let has_clipboard = h
        .world_mut()
        .get_resource_mut::<Clipboard>()
        .is_some_and(|mut clipboard| clipboard.set_text(sentinel).is_ok());
    fill_in(&mut h, "Steve", PASSWORD);
    for key in [KeyCode::KeyA, KeyCode::KeyC, KeyCode::KeyX] {
        ctrl(&mut h, key);
        h.frames(2);
    }
    // nothing was cut, and the clipboard was not written
    assert_eq!(value_of_field(&mut h, "Password"), PASSWORD);
    if has_clipboard {
        let mut read = h.world_mut().resource_mut::<Clipboard>().fetch_text();
        h.frames(2);
        if let Some(Ok(text)) = read.poll_result() {
            assert_eq!(text, sentinel);
        }
    }
    // typing still works
    h.press(KeyCode::End);
    h.type_text("!");
    assert_eq!(value_of_field(&mut h, "Password"), format!("{PASSWORD}!"));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_wrong_password_is_said_under_the_field_and_the_dialog_stays() {
    let hub = TestHub::start(vec![Canned::error(
        401,
        "bad_credentials",
        "Wrong username or password.",
    )]);
    let mut h = client(logged_out_folder(), &hub.url);
    open_account(&mut h, LOGGED_OUT);
    fill_in(&mut h, "Steve", PASSWORD);
    h.press(KeyCode::Enter);

    h.wait_for(&L::text("Wrong username or password."), SCREEN);
    assert!(h.is_visible(&dialog(ACCOUNT_TITLE)));
    assert_eq!(account(&h), Account::LoggedOut);
    assert!(!h.folder().join(ACCOUNT_PATH).exists());
    // the form is usable again
    let log_in = h.get(&button("Log in", ACCOUNT_TITLE));
    assert!(h.world().get::<InteractionDisabled>(log_in).is_none());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_hub_that_cannot_be_reached_is_said_in_a_toast() {
    // a privileged port, which no test binds: a port freed a moment ago could be taken by the
    // hub of another test meanwhile, which then answers "No such route."
    let port = 1;
    let mut h = client(logged_out_folder(), &format!("http://127.0.0.1:{port}"));
    open_account(&mut h, LOGGED_OUT);
    fill_in(&mut h, "Steve", PASSWORD);
    h.press(KeyCode::Enter);

    h.wait_for(
        &L::text(&format!(
            "Cannot reach the Rustcraft account service at 127.0.0.1:{port}."
        )),
        SCREEN,
    );
    assert!(h.is_visible(&dialog(ACCOUNT_TITLE)));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn creating_an_account_shows_the_recovery_code_until_it_is_written_down() {
    let hub = TestHub::start(vec![Canned::ok(CREATED), Canned::ok(&certificate_json())]);
    let mut h = client(logged_out_folder(), &hub.url);
    open_account(&mut h, LOGGED_OUT);
    h.click(&L::role(Role::Tab, "Create account"));
    h.wait_for(&L::role(Role::TextInput, "Confirm password"), SCREEN);
    let create = h.get(&button("Create account", ACCOUNT_TITLE));
    assert!(!h.is_visible(&L::text("Forgot password?")));

    h.click(&L::role(Role::TextInput, "Username"));
    h.type_text("Steve");
    h.press(KeyCode::Tab);
    h.type_text(PASSWORD);
    h.press(KeyCode::Tab);
    h.type_text("correct horse");
    h.frames(3);
    h.wait_for(&L::text("Passwords differ"), SCREEN);
    assert!(h.world().get::<InteractionDisabled>(create).is_some());
    h.type_text(" battery");
    h.frames(3);
    assert!(h.world().get::<InteractionDisabled>(create).is_none());
    h.press(KeyCode::Enter);

    h.wait_for(&dialog(RECOVERY_CODE_TITLE), SCREEN);
    h.wait_for(&L::text("RCV-7K2QF-M9XWA-4HTPE"), SCREEN);
    h.frames(2);
    golden(&mut h, RECOVERY_CODE_TITLE, "account_created");
    assert!(matches!(account(&h), Account::LoggedIn(_)));
    // the code is shown again until the button is pressed
    h.press(KeyCode::Escape);
    h.frames(4);
    h.wait_for(&L::text("RCV-7K2QF-M9XWA-4HTPE"), SCREEN);
    h.click(&button("I wrote it down", RECOVERY_CODE_TITLE));
    h.frames(4);
    assert!(!h.is_visible(&dialog(RECOVERY_CODE_TITLE)));
    assert!(!h.is_visible(&L::text("RCV-7K2QF-M9XWA-4HTPE")));
    let requests = hub.requests();
    assert_eq!(requests[0].path, "/v1/accounts");
    assert!(requests[0].body.contains("correct horse battery"));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_forgotten_password_is_recovered_with_the_code() {
    let hub = TestHub::start(vec![Canned::ok(CREATED), Canned::ok(&certificate_json())]);
    let mut h = client(logged_out_folder(), &hub.url);
    open_account(&mut h, LOGGED_OUT);
    h.click(&L::text("Forgot password?"));
    h.wait_for(&dialog(RECOVER_TITLE), SCREEN);
    h.frames(2);
    h.type_text("Steve");
    h.press(KeyCode::Tab);
    h.type_text("RCV-OLD00-OLD00-OLD00");
    h.press(KeyCode::Tab);
    h.type_text("a brand new password");
    h.frames(3);
    h.press(KeyCode::Enter);

    // a new code comes with the new password
    h.wait_for(&dialog(RECOVERY_CODE_TITLE), SCREEN);
    assert!(matches!(account(&h), Account::LoggedIn(_)));
    let requests = hub.requests();
    assert_eq!(requests[0].path, "/v1/recovery");
    assert!(requests[0].body.contains("a brand new password"));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn an_action_that_needs_an_account_asks_for_one_then_goes_on_once_logged_in() {
    let hub = TestHub::start(vec![Canned::ok(SESSION), Canned::ok(&certificate_json())]);
    let mut h = client(logged_out_folder(), &hub.url);
    h.click(&L::role_lang(Role::Button, SKINS_TITLE));
    h.wait_for(&dialog(ACCOUNT_TITLE), SCREEN);
    h.frames(2);
    assert_eq!(h.menu_state(), MenuState::Main);
    fill_in(&mut h, "Steve", PASSWORD);
    h.press(KeyCode::Enter);

    h.wait_until("the skins, once logged in", SCREEN, |world| {
        *world.resource::<State<MenuState>>().get() == MenuState::Skins
    });
    assert!(matches!(account(&h), Account::LoggedIn(_)));
    assert!(!h.is_visible(&dialog(ACCOUNT_TITLE)));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn closing_the_account_dialog_drops_what_needed_it_and_solo_needs_none() {
    let mut h = client(logged_out_folder(), "http://127.0.0.1:1");
    h.click(&L::role_lang(Role::Button, SKINS_TITLE));
    h.wait_for(&dialog(ACCOUNT_TITLE), SCREEN);
    h.frames(2);
    h.press(KeyCode::Escape);
    h.frames(4);
    assert!(!h.is_visible(&dialog(ACCOUNT_TITLE)));
    assert!(h.world().get_resource::<AfterLogIn>().is_none());
    assert_eq!(h.menu_state(), MenuState::Main);

    h.click(&L::lang("home.singleplayer"));
    h.wait_until("the solo screen", SCREEN, |world| {
        *world.resource::<State<MenuState>>().get() == MenuState::Solo
    });
    assert!(h.find(&dialog(ACCOUNT_TITLE)).is_empty());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_logged_in_account_shows_its_hub_and_its_profile_and_logs_out() {
    let hub = TestHub::routes(vec![
        ("GET", "/v1/me".into(), vec![Canned::ok(ME)]),
        (
            "GET",
            "/v1/network/profile".into(),
            vec![Canned::ok(r#"{"coins":42,"played":9,"wins":3,"games":[]}"#)],
        ),
        (
            "DELETE",
            "/v1/sessions/current".into(),
            vec![Canned::empty(204)],
        ),
    ]);
    let mut h = client(logged_in_folder(&hub.url), &hub.url);
    assert!(h.is_visible(&L::role(Role::Button, "Steve")));
    open_account(&mut h, "Steve");
    // the check of the session and the profile on the official network
    wait_for_requests(&mut h, &hub, 2);
    let mut paths: Vec<String> = hub.requests().into_iter().map(|r| r.path).collect();
    paths.sort();
    assert_eq!(paths, ["/v1/me", "/v1/network/profile"]);
    h.wait_for(&L::text("Official server: 42 shards, 3 wins"), SCREEN);
    h.wait_for(
        &L::text("Certificate valid until 2100-01-01 00:00 UTC"),
        SCREEN,
    );
    h.wait_for(
        &L::text(&format!(
            "Signed in to {}",
            hub.url.trim_start_matches("http://")
        )),
        SCREEN,
    );

    h.click(&button("Log out", ACCOUNT_TITLE));
    h.wait_for(&L::role(Role::Button, LOGGED_OUT), SCREEN);
    assert_eq!(account(&h), Account::LoggedOut);
    assert!(!h.folder().join(ACCOUNT_PATH).exists());
    h.wait_for(&L::text("Logged out."), SCREEN);
    wait_for_requests(&mut h, &hub, 3);
    let requests = hub.requests();
    assert_eq!(requests[2].method, "DELETE");
    assert_eq!(requests[2].path, "/v1/sessions/current");
    for request in &requests {
        assert_eq!(request.header("authorization"), Some("Bearer tok"));
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_signed_in_dialog_matches_its_golden() {
    let hub = "http://127.0.0.1:1";
    let mut h = client(logged_in_folder(hub), hub);
    open_account(&mut h, "Steve");
    h.wait_for(
        &L::text("Certificate valid until 2100-01-01 00:00 UTC"),
        SCREEN,
    );
    // no hub answers there: the profile on the official network is not known
    h.wait_for(&L::text("Official server: profile unavailable"), SCREEN);
    golden(&mut h, ACCOUNT_TITLE, "account_signed_in");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_session_the_hub_no_longer_knows_logs_out() {
    let hub = TestHub::routes(vec![(
        "GET",
        "/v1/me".into(),
        vec![Canned::error(401, "unauthorized", "Log in again.")],
    )]);
    let mut h = client(logged_in_folder(&hub.url), &hub.url);
    h.click(&L::role(Role::Button, "Steve"));

    h.wait_for(&L::text("Your session ended. Log in again."), SCREEN);
    assert_eq!(account(&h), Account::LoggedOut);
    assert!(!h.folder().join(ACCOUNT_PATH).exists());
    h.frames(3);
    assert!(!h.is_visible(&dialog(ACCOUNT_TITLE)));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn logging_in_leaves_the_player_its_solo_worlds() {
    let hub = "http://127.0.0.1:1";
    let folder = logged_in_folder(hub).with_world("Kept").with_items(
        "Kept",
        "Steve",
        &[(0, ItemId::Stick, 5)],
    );
    let mut h = client(folder, hub);
    assert_eq!(
        h.world().resource::<CurrentPlayerProfile>().id,
        player_id(&Uuid::from_u128(1))
    );
    h.click(&L::lang("home.singleplayer"));
    h.play_world("Kept");
    h.wait_for_game_state(GameState::Game, SERVER);
    // the world was seeded for the solo player, whatever its name: logged in, it is still it
    h.wait_until("the solo player", SERVER, |w| {
        w.try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
            .and_then(|mut players| players.single(w).ok().map(|player| player.id))
            == Some(solo_player_id())
    });
    h.wait_until("the inventory saved before the log-in", SERVER, |w| {
        slot(w, 0) == Some((ItemId::Stick, 5))
    });
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_session_the_hub_no_longer_knows_at_renewal_logs_out() {
    let hub = TestHub::start(vec![Canned::error(401, "unauthorized", "Log in again.")]);
    let folder = logged_in_folder(&hub.url);
    let path = folder.path().join(ACCOUNT_PATH);
    let mut file = AccountFile::load(&path).unwrap().unwrap();
    // a certificate past half of its life, which the game renews at start
    file.expires_at = Some(unix_now() + 60);
    file.save(&path).unwrap();
    let mut h = client(folder, &hub.url);

    h.wait_for(&L::text("Your session ended. Log in again."), SCREEN);
    assert_eq!(hub.requests()[0].path, "/v1/certificates");
    assert_eq!(account(&h), Account::LoggedOut);
    assert!(!h.folder().join(ACCOUNT_PATH).exists());
    h.wait_for(&L::role(Role::Button, LOGGED_OUT), SCREEN);
}
