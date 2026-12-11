//! The friends of the account, against a stand-in for the hub: their drawer over the main menu
//! and its badge, a request sent and one accepted, the settings, joining a friend through the
//! relay, and the drawer over a solo world, whose invite opens the world to friends first.

use web_time::Duration;

use accesskit::Role;
use bevy::input::keyboard::KeyCode;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::math::Vec2;
use bevy::prelude::{ChildOf, State, Text, With};
use serde_json::{json, Value};
use uuid::Uuid;

use super::account::logged_in_folder;
use super::game::enter_world_with;
use super::harness::{Harness, Options, SCREEN, SERVER, STARTUP};
use super::locator::Locator as L;
use crate::account::test_hub::{Canned, Recorded, Route, TestHub};
use crate::friends::presence::left;
use crate::i18n::{tr, trf};
use crate::network::friends::{FriendBridge, FriendsHosting};
use crate::network::session::SessionOrigin;
use crate::state::GameState;
use crate::ui::golden::scaled;
use crate::ui::menus::connect_error::TRY_AGAIN;
use crate::ui::menus::friends::{
    CopyCodeButton, FriendSettingsButton, FriendsDrawer, FriendsRoot, HostFoot, HostSwitch,
};
use crate::ui::menus::pause::PauseMenu;
use crate::ui::menus::MenuState;
use crate::ui::widgets::dialog::{DialogPanel, DialogRoot};
use crate::ui::widgets::drawer::Drawer;
use crate::ui::widgets::friends_button::{FriendsButton, FRIENDS_LABEL};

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

/// Waits for the drawer of the friends to be in place, slid in.
#[track_caller]
fn wait_for_the_drawer(h: &mut Harness) {
    h.wait_until("the friends' drawer in place", SCREEN, |world| {
        world
            .try_query_filtered::<&Drawer, With<FriendsRoot>>()
            .is_some_and(|mut drawers| drawers.iter(world).any(Drawer::is_open))
    });
}

/// Waits for the drawer of the friends to be gone, slid out.
#[track_caller]
fn wait_for_no_drawer(h: &mut Harness) {
    h.wait_until("the friends' drawer gone", SCREEN, |world| {
        world
            .try_query::<&FriendsRoot>()
            .is_some_and(|mut roots| roots.iter(world).next().is_none())
    });
}

/// A client logged in to `hub` on the main menu, the drawer of the friends open by their key
/// and showing them.
fn friends_drawer(hub: &TestHub) -> Harness {
    let mut h = main_menu(hub);
    h.press(KeyCode::F2);
    wait_for_the_drawer(&mut h);
    h.wait_for(&card("Casey"), SCREEN);
    h
}

fn card(name: &str) -> L {
    L::role(Role::ListItem, name)
}

/// The button of the drawer whose label is the text of the language key `key`.
fn drawer_button(key: &str) -> L {
    L::role_lang(Role::Button, key).within(L::marker::<FriendsRoot>())
}

/// The button of the row of `name` whose label is the text of the language key `key`.
fn row_button(name: &str, key: &str) -> L {
    L::role_lang(Role::Button, key).within(card(name))
}

/// Whether the focus is in the drawer of the friends.
fn focus_in_the_drawer(h: &Harness) -> bool {
    let world = h.world();
    let Some(mut entity) = world.resource::<InputFocus>().get() else {
        return false;
    };
    loop {
        if world.get::<FriendsRoot>(entity).is_some() {
            return true;
        }
        match world.get::<ChildOf>(entity) {
            Some(parent) => entity = parent.parent(),
            None => return false,
        }
    }
}

fn count<C: bevy::prelude::Component>(h: &Harness) -> usize {
    h.world()
        .try_query::<&C>()
        .map_or(0, |mut query| query.iter(h.world()).count())
}

#[track_caller]
fn wait_for_no_toast(h: &mut Harness) {
    h.wait_until(
        "the toasts gone",
        scaled(Duration::from_secs(12)),
        |world| {
            world
                .try_query::<&crate::ui::widgets::toast::Toast>()
                .is_some_and(|mut toasts| toasts.iter(world).next().is_none())
        },
    );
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
fn the_drawer_slides_over_the_main_menu_keeps_tab_and_escape_gives_the_focus_back() {
    let hub = hub_with(view(), Vec::new());
    let mut h = main_menu(&hub);
    let before = h.world().resource::<InputFocus>().get();
    assert!(before.is_some(), "the main menu focuses a button");
    h.press(KeyCode::F2);
    wait_for_the_drawer(&mut h);
    h.wait_for(&card("Casey"), SCREEN);
    // over the main menu, which stays behind it
    assert_eq!(h.menu_state(), MenuState::Main);
    assert!(h.is_visible(&L::lang("home.singleplayer")));
    assert!(h.is_visible(&L::marker::<FriendsDrawer>()));
    assert!(h.is_visible(&L::marker::<FriendSettingsButton>()));
    wait_for_no_toast(&mut h);
    h.frames(3);
    h.assert_layout_sane();
    h.snapshot("drawer_over_the_main_menu");
    // Tab never leaves the drawer
    assert!(focus_in_the_drawer(&h));
    for _ in 0..24 {
        h.press(KeyCode::Tab);
        assert!(focus_in_the_drawer(&h), "Tab left the drawer");
    }
    // Escape closes it, and asks nothing of the main menu behind it
    h.press(KeyCode::Escape);
    wait_for_no_drawer(&mut h);
    assert_eq!(h.world().resource::<InputFocus>().get(), before);
    assert_eq!(h.menu_state(), MenuState::Main);
    assert_eq!(count::<DialogRoot>(&h), 0);
    // its key opens it again and closes it, a click on the veil too
    h.press(KeyCode::F2);
    wait_for_the_drawer(&mut h);
    h.press(KeyCode::F2);
    wait_for_no_drawer(&mut h);
    h.press(KeyCode::F2);
    wait_for_the_drawer(&mut h);
    h.click_at(Vec2::new(40.0, 40.0));
    wait_for_no_drawer(&mut h);
    assert_eq!(h.world().resource::<InputFocus>().get(), before);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_drawer_shows_the_friends_by_group_and_a_selected_row_unfolds_the_rest() {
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
    h.wait_for(&L::lang("friends.notice.request"), SCREEN);
    h.wait_for(&L::lang("friends.notice.invite"), SCREEN);

    // the button of the main menu opens the drawer too
    h.click(&L::role_lang(Role::Button, "home.friends"));
    wait_for_the_drawer(&mut h);
    h.wait_for(&card("Casey"), SCREEN);
    for key in [
        "friends.presence.hosting",
        "friends.presence.seen",
        "friends.list.online",
    ] {
        h.wait_for(&L::lang(key), SCREEN);
    }
    let requests = trf("friends.list.tab_requests_count", &[("count", &2)]);
    assert!(h.is_visible(&L::role(Role::Tab, &requests)));
    let friends = trf("friends.list.tab_friends_count", &[("count", &3)]);
    assert!(h.is_visible(&L::role(Role::Tab, &friends)));
    // who invites comes first, then who is online, then who is not
    let top = |h: &mut Harness, name: &str| h.center_of(&card(name)).y;
    assert!(top(&mut h, "Casey") < top(&mut h, "Robin"));
    assert!(top(&mut h, "Robin") < top(&mut h, "Sam"));
    // the invite of Casey is answered from its row; nobody is invited from the menus
    assert!(h.is_visible(&row_button("Casey", "friends.list.join")));
    assert!(h.find(&drawer_button("friends.list.invite")).is_empty());
    // nothing is unfolded until a row is selected: Casey's then offers the rest
    assert!(h.find(&drawer_button("friends.list.remove")).is_empty());
    let casey = h.get(&card("Casey"));
    h.world_mut()
        .resource_mut::<InputFocus>()
        .set(casey, FocusCause::Navigated);
    for key in [
        "friends.list.decline_invite",
        "friends.list.remove",
        "friends.list.block",
    ] {
        h.wait_for(&row_button("Casey", key), SCREEN);
    }
    wait_for_no_toast(&mut h);
    h.frames(3);
    h.assert_layout_sane();
    h.snapshot("drawer_row_unfolded");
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
    let mut h = friends_drawer(&hub);
    h.click(&L::role_lang(Role::TextInput, "friends.list.add_field"));
    h.type_text("Nobody");
    h.press(KeyCode::Enter);
    let request = wait_for_request(&mut h, &hub, "POST", "/v1/friends/requests");
    assert_eq!(
        serde_json::from_str::<Value>(&request.body).unwrap(),
        json!({"name": "Nobody"})
    );
    h.wait_for(&L::lang("friends.list.no_such_player"), SCREEN);
    // a request to oneself never goes
    h.press(KeyCode::Backspace);
    for _ in 0..6 {
        h.press(KeyCode::Backspace);
    }
    h.type_text("steve");
    h.press(KeyCode::Enter);
    h.wait_for(&L::lang("friends.list.yourself"), SCREEN);
    assert_eq!(requests_to(&hub, "POST", "/v1/friends/requests").len(), 1);
    // Escape in the field closes the drawer
    h.press(KeyCode::Escape);
    wait_for_no_drawer(&mut h);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn accepting_a_request_makes_a_friend() {
    let accept = format!("/v1/friends/requests/{}/accept", id(ALEX));
    let hub = hub_with(
        view(),
        vec![("POST", accept.clone(), vec![Canned::empty(204)])],
    );
    let mut h = friends_drawer(&hub);
    let requests = trf("friends.list.tab_requests_count", &[("count", &2)]);
    h.click(&L::role(Role::Tab, &requests));
    // the invite first, then the request received, then the one sent
    h.wait_for(&card("Alex"), SCREEN);
    assert!(h.is_visible(&L::lang("friends.list.incoming_line")));
    assert!(h.is_visible(&L::lang("friends.list.outgoing_line")));
    // each is answered from its row
    assert!(h.is_visible(&row_button("Alex", "friends.list.accept")));
    assert!(h.is_visible(&row_button("Alex", "friends.list.decline")));
    assert!(h.is_visible(&row_button("Notch", "common.cancel")));
    wait_for_no_toast(&mut h);
    h.frames(3);
    h.assert_layout_sane();
    h.snapshot("drawer_requests");
    // the keyboard alone: down to the request, Enter goes to Accept, and Enter again accepts
    h.tab_until("Casey", 12);
    h.press_until(KeyCode::ArrowDown, "Alex", 3);
    h.press(KeyCode::Enter);
    assert_eq!(h.focus_label().as_deref(), Some(tr("friends.list.accept")));
    h.press(KeyCode::Enter);
    wait_for_request(&mut h, &hub, "POST", &accept);
    h.wait_for(&L::lang("friends.list.now_friends"), SCREEN);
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
    let mut h = friends_drawer(&hub);
    h.click(&L::marker::<FriendSettingsButton>());
    let dialog = || L::role_lang(Role::Dialog, "friends.settings.title");
    h.wait_for(&dialog(), SCREEN);
    h.hover_at(Vec2::ZERO);
    h.frames(2);
    h.assert_screenshot_of(
        &L::marker::<DialogPanel>().within(dialog()),
        "dialog_friends_settings",
    );
    h.click(
        &L::role_lang(Role::RadioButton, "common.off").within(L::role_lang(
            Role::RadioGroup,
            "friends.settings.accept_requests",
        )),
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
    let mut h = friends_drawer(&hub);
    h.click(&row_button("Casey", "friends.list.join"));
    wait_for_request(&mut h, &hub, "POST", &join);
    h.wait_until("the session of Casey's world", SCREEN, |world| {
        world
            .get_resource::<SessionOrigin>()
            .is_some_and(|origin| origin.name() == "Casey's world")
            && *world.resource::<State<GameState>>().get() == GameState::PreGameLoading
    });
    assert!(h.world().contains_resource::<FriendBridge>());
    // the drawer goes with the menus
    wait_for_no_drawer(&mut h);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn trying_a_friend_s_world_again_asks_the_hub_for_another_guest_token() {
    let join = format!("/v1/friends/{}/join", id(CASEY));
    let ticket = json!({
        "kind": "hosting",
        "host": "Casey",
        // nothing listens there: the session finds no answer
        "guest": {"guest_token": "01".repeat(16), "relay": "127.0.0.1:9"},
    });
    let hub = hub_with(
        view(),
        vec![("POST", join.clone(), vec![Canned::ok(&ticket.to_string())])],
    );
    let mut h = friends_drawer(&hub);
    h.click(&row_button("Casey", "friends.list.join"));
    wait_for_request(&mut h, &hub, "POST", &join);
    // the bridge stopped with the session, and a page's token was spent on its connection
    let world = trf("friends.join.world_of", &[("name", &"Casey")]);
    let unreachable = trf("connect.cannot_reach", &[("name", &world)]);
    h.wait_for(&L::role(Role::Dialog, &unreachable), SERVER);
    h.click(&L::role_lang(Role::Button, TRY_AGAIN));
    h.wait_until("another guest token", SCREEN, |_| {
        requests_to(&hub, "POST", &join).len() == 2
    });
    h.wait_until("the session of the friend's world again", SCREEN, |world| {
        *world.resource::<State<GameState>>().get() == GameState::PreGameLoading
    });
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_drawer_slides_over_a_solo_world_and_an_invite_opens_it_to_friends() {
    let invite = format!("/v1/friends/{}/invite", id(ROBIN));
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
    // the key of the friends opens the drawer over the game itself
    h.press(KeyCode::F2);
    wait_for_the_drawer(&mut h);
    h.wait_for(&card("Casey"), SCREEN);
    assert!(focus_in_the_drawer(&h));
    // in a world of the player's own: a friend online is invited from its row, and the foot
    // opens the world to friends
    assert!(h.is_visible(&row_button("Robin", "friends.list.invite")));
    assert!(h.is_visible(&L::marker::<HostFoot>()));
    assert!(h.is_visible(&L::marker::<HostSwitch>()));
    assert!(h.find(&L::marker::<CopyCodeButton>()).is_empty());
    wait_for_no_toast(&mut h);
    h.frames(3);
    h.assert_layout_sane();
    h.snapshot("drawer_over_a_world");
    // Escape closes it, and does not open the game menu behind it
    h.press(KeyCode::Escape);
    wait_for_no_drawer(&mut h);
    assert_eq!(count::<PauseMenu>(&h), 0);
    assert_eq!(h.world().resource::<InputFocus>().get(), None);
    // from the game menu, its button opens the drawer, and gets the focus back
    h.press(KeyCode::Escape);
    h.click(&L::marker::<FriendsButton>().within(L::marker::<PauseMenu>()));
    wait_for_the_drawer(&mut h);
    h.press(KeyCode::Escape);
    wait_for_no_drawer(&mut h);
    assert_eq!(count::<PauseMenu>(&h), 1);
    assert_eq!(h.focus_label().as_deref(), Some(tr(FRIENDS_LABEL)));
    // and the key of the friends opens it over the game menu
    h.press(KeyCode::F2);
    wait_for_the_drawer(&mut h);
    h.wait_for(&card("Robin"), SCREEN);
    h.click(&row_button("Robin", "friends.list.invite"));
    // the world opens to friends first, then the invite goes
    wait_for_request(&mut h, &hub, "POST", "/v1/hosting");
    wait_for_request(&mut h, &hub, "POST", &invite);
    h.wait_for(&L::lang("friends.invite.sent"), SCREEN);
    assert!(h.world().resource::<FriendsHosting>().code().is_some());
    // the foot shows the code and what copies it; its switch closes the world again
    h.wait_for(&L::marker::<CopyCodeButton>(), SCREEN);
    h.wait_for(&L::lang("friends.code"), SCREEN);
    h.frames(3);
    h.assert_layout_sane();
    h.snapshot("drawer_world_open_to_friends");
    h.click(&L::marker::<HostSwitch>());
    wait_for_request(&mut h, &hub, "DELETE", "/v1/hosting");
    h.wait_until("the world closed to friends", SCREEN, |world| {
        world.resource::<FriendsHosting>().code().is_none()
    });
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_sync_changes_the_rows_in_place_and_keeps_the_focus_where_it_is() {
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
    let mut h = friends_drawer(&hub);
    // Casey's row, selected, unfolds Decline invite, which takes the focus
    let casey = h.get(&card("Casey"));
    h.world_mut()
        .resource_mut::<InputFocus>()
        .set(casey, FocusCause::Navigated);
    let declines = || row_button("Casey", "friends.list.decline_invite");
    h.wait_for(&declines(), SCREEN);
    let decline = h.get(&declines());
    h.world_mut()
        .resource_mut::<InputFocus>()
        .set(decline, FocusCause::Navigated);
    // the drawer asks again every 3 s
    let syncs = scaled(Duration::from_secs(10));
    h.wait_for(&L::text_containing(tr("friends.phase.waiting")), syncs);
    h.wait_for(&card("Jordan"), SCREEN);
    h.wait_for(&L::text_containing(&left(40)), SCREEN);
    // the same row, the same button, still focused
    assert_eq!(h.get(&card("Casey")), casey);
    assert_eq!(h.get(&declines()), decline);
    assert_eq!(h.world().resource::<InputFocus>().get(), Some(decline));
    // the countdown goes on between two syncs
    h.wait_for(&L::text_containing(&left(38)), syncs);
    assert_eq!(h.world().resource::<InputFocus>().get(), Some(decline));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_long_name_is_cut_to_its_row_and_leaves_the_buttons_their_room() {
    let long = "W".repeat(20);
    let mut view = view();
    view["friends"][0]["name"] = json!(long);
    view["invites"][0]["from"]["name"] = json!(long);
    let hub = hub_with(view, Vec::new());
    let mut h = main_menu(&hub);
    h.press(KeyCode::F2);
    wait_for_the_drawer(&mut h);
    h.wait_for(&card(&long), SCREEN);
    // the row shows the start of the name, and says it goes on
    h.wait_until("the name cut to its row", SCREEN, |world| {
        world.try_query::<&Text>().is_some_and(|mut texts| {
            texts.iter(world).any(|text| {
                text.0 != long && text.0.starts_with('W') && text.0.ends_with('\u{2026}')
            })
        })
    });
    wait_for_no_toast(&mut h);
    h.frames(3);
    assert!(h.is_visible(&row_button(&long, "friends.list.join")));
    h.assert_layout_sane();
    h.snapshot("drawer_long_name");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn without_friends_the_drawer_tells_how_to_add_one_and_where_to_join_them() {
    let hub = hub_with(json!({"friends": []}), Vec::new());
    let mut h = main_menu(&hub);
    wait_for_request(&mut h, &hub, "POST", "/v1/friends/sync");
    h.press(KeyCode::F2);
    wait_for_the_drawer(&mut h);
    for key in [
        "friends.list.empty_friends",
        "friends.list.empty_friends_line",
        "friends.list.empty_friends_where",
    ] {
        h.wait_for(&L::lang(key), SCREEN);
    }
    h.frames(3);
    h.assert_layout_sane();
    h.snapshot("drawer_without_friends");
}
