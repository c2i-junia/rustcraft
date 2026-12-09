//! The friends of the account, against a stand-in for the hub: their screen and its badge, a
//! request sent and one accepted, the settings, joining a friend through the relay, and their
//! panel over a solo world, whose invite opens the world to friends first.

use std::time::Duration;

use accesskit::Role;
use bevy::input::keyboard::KeyCode;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::math::Vec2;
use bevy::prelude::State;
use serde_json::{json, Value};
use uuid::Uuid;

use super::account::logged_in_folder;
use super::game::enter_world_with;
use super::harness::{Harness, Options, SCREEN, STARTUP};
use super::locator::Locator as L;
use crate::account::test_hub::{Canned, Recorded, Route, TestHub};
use crate::network::friends::{FriendBridge, FriendsHosting};
use crate::network::session::SessionOrigin;
use crate::state::GameState;
use crate::ui::golden::scaled;
use crate::ui::menus::friends::{FriendsPane, FriendsRoot};
use crate::ui::menus::MenuState;
use crate::ui::widgets::dialog::DialogPanel;

const CASEY: u128 = 0xca5e;
const ROBIN: u128 = 0x40b1;
const SAM: u128 = 0x5a3;
const ALEX: u128 = 0xa1e;

fn id(account: u128) -> String {
    Uuid::from_u128(account).to_string()
}

/// Steve's friends: Casey hosts its world and invites him, Robin waits for a game of Bed Wars,
/// Sam is offline; Alex asks to be friends, Notch was asked, Griefer is blocked.
fn view() -> Value {
    json!({
        "friends": [
            {"account": id(CASEY), "name": "Casey", "joinable": true, "level": 12,
             "presence": {"state": "hosting", "guests": 1, "max": 4}},
            {"account": id(ROBIN), "name": "Robin", "joinable": false, "level": 3,
             "presence": {"state": "game", "game": "bedwars", "phase": "playing"}},
            {"account": id(SAM), "name": "Sam",
             "presence": {"state": "offline", "seen_secs": 10_900}},
        ],
        "incoming": [{"player": {"account": id(ALEX), "name": "Alex"}, "sent_secs": 120}],
        "outgoing": [{"player": {"account": id(0x404), "name": "Notch"}, "sent_secs": 30}],
        "invites": [{"from": {"account": id(CASEY), "name": "Casey"},
                     "place": {"state": "hosting", "guests": 1, "max": 4},
                     "sent_secs": 20, "expires_secs": 280}],
        "blocked": [{"account": id(0xbad), "name": "Griefer"}],
    })
}

/// A hub that answers every sync with `view`, and `others`.
fn hub_with(view: Value, mut others: Vec<Route>) -> TestHub {
    let mut routes: Vec<Route> = vec![(
        "POST",
        "/v1/friends/sync".into(),
        vec![Canned::ok(&view.to_string())],
    )];
    routes.append(&mut others);
    TestHub::routes(routes)
}

fn options(hub: &TestHub) -> Options {
    Options {
        player_name: None,
        hub: Some(hub.url.clone()),
        friends: true,
        ..Options::default()
    }
}

/// A client logged in as Steve to `hub`, on the main menu.
fn main_menu(hub: &TestHub) -> Harness {
    let mut h = Harness::start(logged_in_folder(&hub.url), options(hub));
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h
}

/// A client logged in to `hub` on the friends' screen, which shows the friends.
fn friends_screen(hub: &TestHub) -> Harness {
    let mut h = main_menu(hub);
    h.click(&L::role(Role::Button, "Friends"));
    h.wait_until("the friends' screen", SCREEN, |world| {
        *world.resource::<State<MenuState>>().get() == MenuState::Friends
    });
    h.wait_for(&card("Casey"), SCREEN);
    h
}

fn card(name: &str) -> L {
    L::role(Role::ListItem, name)
}

fn pane_button(label: &str) -> L {
    L::role(Role::Button, label).within(L::marker::<FriendsRoot>())
}

fn requests_to(hub: &TestHub, method: &str, path: &str) -> Vec<Recorded> {
    hub.requests()
        .into_iter()
        .filter(|request| request.method == method && request.path == path)
        .collect()
}

#[track_caller]
fn wait_for_request(h: &mut Harness, hub: &TestHub, method: &str, path: &str) -> Recorded {
    h.wait_until(&format!("{method} {path}"), SCREEN, |_| {
        !requests_to(hub, method, path).is_empty()
    });
    requests_to(hub, method, path).remove(0)
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_friends_screen_shows_where_each_friend_is_and_matches_its_golden() {
    let hub = hub_with(view(), Vec::new());
    let mut h = main_menu(&hub);
    // the main menu says what waits: a request and an invite, and two friends online
    h.wait_for(&L::text("2").within(L::name("Friends waiting")), SCREEN);
    let sync = wait_for_request(&mut h, &hub, "POST", "/v1/friends/sync");
    assert_eq!(
        serde_json::from_str::<Value>(&sync.body).unwrap(),
        json!({"activity": "menus"})
    );
    assert_eq!(sync.header("authorization"), Some("Bearer tok"));
    // and the toasts of the first view: the request and the invite
    h.wait_for(&L::text("Alex wants to be your friend"), SCREEN);
    h.wait_for(&L::text("Casey invites you to play"), SCREEN);

    h.click(&L::role(Role::Button, "Friends"));
    h.wait_for(&card("Casey"), SCREEN);
    for line in [
        "Hosting their world \u{b7} 1/4",
        "Playing Bed Wars \u{b7} playing",
        "Offline \u{b7} seen 3 h ago",
        "Invites you",
        "\u{2666}12",
        "2 online",
    ] {
        h.wait_for(&L::text(line), SCREEN);
    }
    assert!(h.is_visible(&L::role(Role::Tab, "Requests (2)")));
    assert!(h.is_visible(&L::role(Role::Tab, "Friends (3)")));
    // Casey, first, is selected: its invite can be accepted
    assert!(h.is_visible(&pane_button("Accept invite")));
    assert!(h.is_visible(&pane_button("Decline invite")));
    // the toasts gone, the cursor in a corner
    h.wait_until(
        "the toasts gone",
        scaled(Duration::from_secs(12)),
        |world| {
            world
                .try_query::<&crate::ui::widgets::toast::Toast>()
                .is_some_and(|mut toasts| toasts.iter(world).next().is_none())
        },
    );
    h.hover_at(Vec2::ZERO);
    h.frames(2);
    h.assert_screenshot("menu_friends");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_request_to_nobody_says_why_under_the_field() {
    let hub = hub_with(
        view(),
        vec![(
            "POST",
            "/v1/friends/requests".into(),
            vec![Canned::error(404, "not_found", "No such account.")],
        )],
    );
    let mut h = friends_screen(&hub);
    h.click(&L::role(Role::TextInput, "Add a friend"));
    h.type_text("Nobody");
    h.press(KeyCode::Enter);
    let request = wait_for_request(&mut h, &hub, "POST", "/v1/friends/requests");
    assert_eq!(
        serde_json::from_str::<Value>(&request.body).unwrap(),
        json!({"name": "Nobody"})
    );
    h.wait_for(&L::text("No player is called Nobody"), SCREEN);
    // a request to oneself never goes
    h.press(KeyCode::Backspace);
    for _ in 0..6 {
        h.press(KeyCode::Backspace);
    }
    h.type_text("steve");
    h.press(KeyCode::Enter);
    h.wait_for(&L::text("That is you"), SCREEN);
    assert_eq!(requests_to(&hub, "POST", "/v1/friends/requests").len(), 1);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn accepting_a_request_makes_a_friend() {
    let accept = format!("/v1/friends/requests/{}/accept", id(ALEX));
    let hub = hub_with(
        view(),
        vec![("POST", accept.clone(), vec![Canned::empty(204)])],
    );
    let mut h = friends_screen(&hub);
    h.click(&L::role(Role::Tab, "Requests (2)"));
    // the invite first, then the request received, then the one sent
    h.wait_for(&card("Alex"), SCREEN);
    assert!(h.is_visible(&L::text("Wants to be your friend \u{b7} 2 min ago")));
    assert!(h.is_visible(&L::text("Request sent just now")));
    h.wait_until(
        "the toasts gone",
        scaled(Duration::from_secs(12)),
        |world| {
            world
                .try_query::<&crate::ui::widgets::toast::Toast>()
                .is_some_and(|mut toasts| toasts.iter(world).next().is_none())
        },
    );
    h.click(&card("Alex"));
    h.wait_for(&pane_button("Accept"), SCREEN);
    h.hover_at(Vec2::ZERO);
    h.frames(2);
    h.assert_screenshot("menu_friends_requests");
    // nothing to join on a request: Enter goes to Accept, and Enter again accepts
    h.press(KeyCode::Enter);
    assert_eq!(h.focus_label().as_deref(), Some("Accept"));
    h.press(KeyCode::Enter);
    wait_for_request(&mut h, &hub, "POST", &accept);
    h.wait_for(&L::text("You and Alex are friends now"), SCREEN);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_settings_of_the_friends_go_to_the_hub() {
    let hub = hub_with(
        view(),
        vec![(
            "PUT",
            "/v1/friends/settings".into(),
            vec![Canned::ok(
                r#"{"accept_requests":false,"appear_offline":false}"#,
            )],
        )],
    );
    let mut h = friends_screen(&hub);
    h.click(&L::role(Role::Button, "Settings"));
    let dialog = || L::role(Role::Dialog, "Friends settings");
    h.wait_for(&dialog(), SCREEN);
    h.hover_at(Vec2::ZERO);
    h.frames(2);
    h.assert_screenshot_of(
        &L::marker::<DialogPanel>().within(dialog()),
        "dialog_friends_settings",
    );
    h.click(
        &L::role(Role::RadioButton, "Off")
            .within(L::role(Role::RadioGroup, "Accept friend requests")),
    );
    let put = wait_for_request(&mut h, &hub, "PUT", "/v1/friends/settings");
    assert_eq!(
        serde_json::from_str::<Value>(&put.body).unwrap(),
        json!({"accept_requests": false, "appear_offline": false})
    );
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn joining_a_friend_that_hosts_its_world_goes_through_the_relay() {
    let join = format!("/v1/friends/{}/join", id(CASEY));
    let ticket = json!({
        "kind": "hosting",
        "host": "Casey",
        // nothing listens there: the bridge starts all the same
        "guest": {"guest_token": "01".repeat(16), "relay": "127.0.0.1:9"},
    });
    let hub = hub_with(
        view(),
        vec![("POST", join.clone(), vec![Canned::ok(&ticket.to_string())])],
    );
    let mut h = friends_screen(&hub);
    h.click(&pane_button("Accept invite"));
    wait_for_request(&mut h, &hub, "POST", &join);
    h.wait_until("the session of Casey's world", SCREEN, |world| {
        world
            .get_resource::<SessionOrigin>()
            .is_some_and(|origin| origin.name() == "Casey's world")
            && *world.resource::<State<GameState>>().get() == GameState::PreGameLoading
    });
    assert!(h.world().contains_resource::<FriendBridge>());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_friends_open_over_a_solo_world_and_an_invite_opens_it_to_friends() {
    let invite = format!("/v1/friends/{}/invite", id(CASEY));
    let hosting = json!({
        "code": "K7Q4PM",
        "host_token": "02".repeat(16),
        "relay": "127.0.0.1:9",
    });
    let hub = hub_with(
        view(),
        vec![
            (
                "POST",
                "/v1/hosting".into(),
                vec![Canned::ok(&hosting.to_string())],
            ),
            ("POST", invite.clone(), vec![Canned::empty(204)]),
            ("DELETE", "/v1/hosting".into(), vec![Canned::empty(204)]),
        ],
    );
    let folder = logged_in_folder(&hub.url).with_world("Kept");
    let mut h = enter_world_with(folder, "Kept", options(&hub));
    // the game tells the hub the player is in a world of its own
    h.wait_until("a sync from the world", SCREEN, |_| {
        requests_to(&hub, "POST", "/v1/friends/sync")
            .iter()
            .any(|sync| sync.body.contains("solo"))
    });
    h.press(KeyCode::Escape);
    h.click(&L::role(Role::Button, "Friends"));
    h.wait_for(&card("Casey"), SCREEN);
    assert!(h.is_visible(&pane_button("Invite to play")));
    // the key of the friends closes the panel, and opens it again
    h.press(KeyCode::Escape);
    h.wait_until("the panel closed", SCREEN, |world| {
        world
            .try_query::<&FriendsRoot>()
            .is_some_and(|mut roots| roots.iter(world).next().is_none())
    });
    h.press(KeyCode::Escape);
    h.press(KeyCode::F2);
    h.wait_for(&card("Casey"), SCREEN);
    h.click(&pane_button("Invite to play"));
    // the world opens to friends first, then the invite goes
    wait_for_request(&mut h, &hub, "POST", "/v1/hosting");
    wait_for_request(&mut h, &hub, "POST", &invite);
    h.wait_for(&L::text("Invite sent to Casey"), SCREEN);
    assert!(h.world().resource::<FriendsHosting>().code().is_some());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_sync_changes_the_cards_in_place_and_keeps_the_focus_where_it_is() {
    // the next views: Robin's game started, the invite runs out, Jordan is a friend now
    let mut later = view();
    later["friends"][1]["presence"]["phase"] = json!("waiting");
    later["invites"][0]["expires_secs"] = json!(40);
    later["friends"].as_array_mut().unwrap().push(json!({
        "account": id(0x10), "name": "Jordan", "presence": {"state": "menus"},
    }));
    let hub = TestHub::routes(vec![(
        "POST",
        "/v1/friends/sync".into(),
        vec![
            Canned::ok(&view().to_string()),
            Canned::ok(&later.to_string()),
        ],
    )]);
    let mut h = friends_screen(&hub);
    let casey = h.get(&card("Casey"));
    let decline = h.get(&pane_button("Decline invite"));
    h.world_mut()
        .resource_mut::<InputFocus>()
        .set(decline, FocusCause::Navigated);
    // the screen asks again every 3 s
    let syncs = scaled(Duration::from_secs(10));
    h.wait_for(&L::text("Playing Bed Wars \u{b7} waiting"), syncs);
    h.wait_for(&card("Jordan"), SCREEN);
    h.wait_for(&L::text("Invites you to play \u{b7} 40 s left"), SCREEN);
    // the same card, the same button, still focused
    assert_eq!(h.get(&card("Casey")), casey);
    assert_eq!(h.get(&pane_button("Decline invite")), decline);
    assert_eq!(h.world().resource::<InputFocus>().get(), Some(decline));
    // the countdown goes on between two syncs
    h.wait_for(&L::text("Invites you to play \u{b7} 38 s left"), syncs);
    assert_eq!(h.world().resource::<InputFocus>().get(), Some(decline));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_long_name_breaks_inside_its_card_and_the_pane() {
    let long = "W".repeat(20);
    let mut view = view();
    view["friends"][0]["name"] = json!(long);
    view["invites"][0]["from"]["name"] = json!(long);
    let hub = hub_with(view, Vec::new());
    let mut h = main_menu(&hub);
    h.click(&L::role(Role::Button, "Friends"));
    h.wait_for(&card(&long), SCREEN);
    h.wait_until(
        "the toasts gone",
        scaled(Duration::from_secs(12)),
        |world| {
            world
                .try_query::<&crate::ui::widgets::toast::Toast>()
                .is_some_and(|mut toasts| toasts.iter(world).next().is_none())
        },
    );
    h.hover_at(Vec2::ZERO);
    h.frames(2);
    assert!(h.is_visible(&L::text(&long).within(L::marker::<FriendsPane>())));
    h.assert_screenshot("menu_friends_long_name");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn without_friends_the_screen_tells_how_to_add_one_and_where_to_join_them() {
    let hub = hub_with(json!({"friends": []}), Vec::new());
    let mut h = main_menu(&hub);
    wait_for_request(&mut h, &hub, "POST", "/v1/friends/sync");
    h.click(&L::role(Role::Button, "Friends"));
    h.wait_for(&L::text("No friends yet"), SCREEN);
    assert!(h.is_visible(&L::text(
        "Add a friend by their username above: once they accept, you can join each other."
    )));
    assert!(h.is_visible(&L::text(
        "Then join them in one click wherever they play: the official server, a realm or their own world."
    )));
    h.hover_at(Vec2::ZERO);
    h.frames(2);
    h.assert_screenshot("menu_friends_empty");
}
