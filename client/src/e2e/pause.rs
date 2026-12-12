//! The pause menu: opening and closing it, the keyboard, the settings over it, saving, and
//! leaving a world or a server.

use std::fs;
use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use web_time::{Duration, Instant, SystemTime};

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input::keyboard::KeyCode,
    input_focus::InputFocus,
    prelude::*,
    ui::{InteractionDisabled, UiGlobalTransform},
};

use super::connecting::spawn_test_server;
use super::game::{enter_world, enter_world_with};
use super::harness::{scaled, Harness, Options, SCREEN, SERVER, STARTUP};
use super::helpers::{is_in, main_menu_with};
use super::locator::{is_inside, is_shown, Locator as L};
use super::multi::selected_server;
use super::seed::GameFolder;
use crate::constants::{INTERFACE_SETTINGS_PATH, SAVE_PATH};
use crate::network::friends::FriendBridge;
use crate::network::solo_player::solo_player_id;
use crate::network::LocalServerHandle;
use crate::state::GameState;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::{HudBottom, InventoryCell, InventoryRoot, UIMode};
use crate::ui::menus::pause::{
    FriendLinkLine, PauseButton, PauseMenu, SaveState, SaveStateLine, PAUSE_TITLE, SAVING,
    WORLD_SAVED,
};
use crate::ui::menus::settings::controls::PRESS_A_KEY;
use crate::ui::menus::settings::SettingsRoot;
use crate::ui::menus::{MenuState, QUIT_TITLE};
use crate::ui::quit::QUITTING_TITLE;
use crate::ui::settings::InterfaceSettings;
use crate::ui::theme;
use crate::ui::widgets::dev_pill::DevPill;
use crate::ui::widgets::friends_button::{FriendsButton, FRIENDS_LABEL};
use crate::ui::widgets::hints::HintBar;
use rustcraft_protocol::relay::{bridge::GuestBridge, RelayToken};

/// The pause menu, found by its role and title.
fn pause_menu() -> L {
    L::role_lang(Role::Dialog, PAUSE_TITLE)
}

/// A button, found by its role and the language key of its label.
fn button(key: &str) -> L {
    L::role_lang(Role::Button, key)
}

/// The rectangle of `entity`, in physical pixels.
fn rect(world: &World, entity: Entity) -> Rect {
    let center = world.get::<UiGlobalTransform>(entity).unwrap().translation;
    let size = world.get::<ComputedNode>(entity).unwrap().size();
    Rect::from_center_size(center, size)
}

impl Harness {
    /// How many entities carry `C`, shown or not.
    pub(super) fn count<C: Component>(&mut self) -> usize {
        let world = self.world_mut();
        world.query_filtered::<(), With<C>>().iter(world).count()
    }

    /// The focused entity.
    #[track_caller]
    pub(super) fn focused(&self) -> Entity {
        self.world()
            .resource::<InputFocus>()
            .get()
            .expect("something has the focus")
    }

    /// The colour of the focus ring of the focused entity.
    #[track_caller]
    fn focus_ring(&self) -> Color {
        self.world().get::<Outline>(self.focused()).unwrap().color
    }

    /// Whether the focus is inside the pause menu.
    #[track_caller]
    fn focus_in_pause_menu(&mut self) -> bool {
        let focused = self.world().resource::<InputFocus>().get();
        let world = self.world_mut();
        let menu = world
            .query_filtered::<Entity, With<PauseMenu>>()
            .single(world)
            .unwrap();
        focused.is_some_and(|focused| is_inside(world, focused, menu))
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_pause_menu_opens_on_back_to_game_and_escape_returns_to_the_game() {
    let mut h = enter_world(GameFolder::new().with_world("Pause"), "Pause");
    // nothing to aim at, and no hotbar beneath the hints, from the frame the menu first shows
    h.key_down(KeyCode::Escape);
    assert!(h.is_visible(&pause_menu()));
    assert!(!h.is_visible(&L::marker::<HudBottom>()));
    assert_eq!(h.reticle_bars(), 0);
    h.key_up(KeyCode::Escape);
    // the world under the title
    assert!(h.is_visible(&L::text("Pause").within(pause_menu())));
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("pause.back"))
    );
    // the way out of the world apart at the foot of the buttons, the save beneath it
    let labels = [
        "pause.back",
        "journal.title",
        "settings.title",
        "pause.save_quit",
        "pause.save_now",
    ];
    let heights: Vec<f32> = labels
        .iter()
        .map(|label| h.center_of(&button(label).within(pause_menu())).y)
        .collect();
    assert!(
        heights.windows(2).all(|pair| pair[0] < pair[1]),
        "{heights:?}"
    );
    assert!(h.is_visible(&L::lang("keycap.Esc").within(L::marker::<HintBar>())));
    // the friends in their corner; no developer pill out of the developer mode
    assert!(h.is_visible(&L::marker::<FriendsButton>().within(pause_menu())));
    assert!(h.find(&L::marker::<DevPill>()).is_empty());
    h.assert_layout_sane();

    // the hotbar and the reticle are back in the frame the menu is gone
    h.key_down(KeyCode::Escape);
    assert_eq!(h.count::<PauseMenu>(), 0);
    assert!(h.is_visible(&L::marker::<HudBottom>()));
    assert_eq!(h.reticle_bars(), 2);
    h.key_up(KeyCode::Escape);
    assert!(*h.world().resource::<UIMode>() == UIMode::Closed);
    // the Escape that closed it does not open it again
    h.frames(2);
    assert_eq!(h.count::<PauseMenu>(), 0);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_game_menu_says_how_a_friend_s_world_is_reached() {
    let mut h = enter_world(GameFolder::new().with_world("Link"), "Link");
    // a world without friends says nothing of it
    h.press(KeyCode::Escape);
    h.wait_for(&pause_menu(), SCREEN);
    assert!(!h.is_visible(&L::marker::<FriendLinkLine>()));
    h.press(KeyCode::Escape);
    // a friend's bridge that the relay never paired (nothing listens there) goes through the
    // relay, and the menu says so
    let bridge = GuestBridge::start("127.0.0.1:9", RelayToken([1; 16])).unwrap();
    h.world_mut().insert_resource(FriendBridge(bridge));
    h.press(KeyCode::Escape);
    h.wait_for(
        &L::lang("connection.link.relayed").within(pause_menu()),
        SCREEN,
    );
    assert!(h.is_visible(&L::marker::<FriendLinkLine>()));
    h.frames(3);
    h.assert_layout_sane();
    h.snapshot("pause_friend_link");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_keyboard_alone_drives_the_pause_menu() {
    let mut h = enter_world(GameFolder::new().with_world("Keys"), "Keys");
    h.press(KeyCode::Escape);
    h.wait_for(&pause_menu(), SCREEN);
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("pause.back"))
    );
    // the arrows go down the buttons, by the Journal, to the settings
    h.press_until(KeyCode::ArrowDown, "settings.title", 8);
    assert_eq!(h.focus_ring(), theme::accent());

    // Enter opens the settings, and Escape gives the focus back to Settings
    h.press(KeyCode::Enter);
    h.wait_for(&L::role_lang(Role::Tab, "settings.controls"), SCREEN);
    h.press(KeyCode::Escape);
    assert_eq!(h.count::<SettingsRoot>(), 0);
    assert_eq!(h.count::<PauseMenu>(), 1);
    let focused = h.focused();
    assert_eq!(
        h.world().get::<PauseButton>(focused),
        Some(&PauseButton::Settings)
    );
    assert_eq!(h.focus_ring(), theme::accent());
    h.press(KeyCode::Enter);
    h.wait_for(&L::role_lang(Role::Tab, "settings.controls"), SCREEN);
    h.press(KeyCode::Escape);

    // opened by a click, too
    h.click(&button("settings.title"));
    h.wait_for(&L::role_lang(Role::Tab, "settings.controls"), SCREEN);
    h.press(KeyCode::Escape);
    let focused = h.focused();
    assert_eq!(
        h.world().get::<PauseButton>(focused),
        Some(&PauseButton::Settings)
    );
    // closed by a key: the ring shows where Enter goes
    assert_eq!(h.focus_ring(), theme::accent());

    // Tab stays in the menu and goes through the small Save now and the Friends button; so
    // does a click beside its buttons
    h.tab_until("pause.save_now", 12);
    assert!(h.focus_in_pause_menu());
    h.tab_until(FRIENDS_LABEL, 12);
    assert!(h.focus_in_pause_menu());
    h.tab_until("pause.back", 12);
    h.click_at(Vec2::new(10., 10.));
    assert!(h.focus_in_pause_menu());
    // the arrows reach the corner of the friends too, and come back
    h.press_until(KeyCode::ArrowUp, FRIENDS_LABEL, 12);
    h.press_until(KeyCode::ArrowDown, "pause.back", 12);

    h.press(KeyCode::Enter);
    assert_eq!(h.count::<PauseMenu>(), 0);
    assert!(*h.world().resource::<UIMode>() == UIMode::Closed);
}

/// The developer pill of the top-left corner, with the tool of the performance report, and the
/// Friends button of the top-right one fit a small window beside the panel. The pill comes and
/// goes with the developer mode, even turned on in the settings opened from the menu.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_developer_pill_follows_the_developer_mode_and_the_corners_fit_a_small_window() {
    let folder = GameFolder::new()
        .with_world("Corners")
        .with_file("video.ron", "(perf_report: true)")
        .with_file(INTERFACE_SETTINGS_PATH, "(developer_mode: true)");
    let small = Options {
        width: 800,
        height: 600,
        ..default()
    };
    let mut h = enter_world_with(folder, "Corners", small);
    h.press(KeyCode::Escape);
    h.wait_for(&pause_menu(), SCREEN);
    let report = button("pause.perf_report").within(L::marker::<DevPill>());
    h.wait_for(&report, SCREEN);
    assert!(h.is_visible(&L::marker::<FriendsButton>().within(pause_menu())));
    h.frames(2);
    h.assert_layout_sane();
    h.snapshot("pause_800x600");
    // the arrows reach the pill too
    h.press_until(KeyCode::ArrowUp, "pause.perf_report", 12);

    let developer = |h: &mut Harness, on: bool| {
        h.world_mut()
            .resource_mut::<InterfaceSettings>()
            .developer_mode = on;
        h.frames(2);
    };
    developer(&mut h, false);
    assert!(h.find(&L::marker::<DevPill>()).is_empty());
    assert!(h.find(&button("pause.perf_report")).is_empty());
    // turned on over the menu, in the settings opened from it: the pill is there once they
    // close
    h.click(&button("settings.title"));
    h.wait_for(&L::role_lang(Role::Tab, "settings.controls"), SCREEN);
    developer(&mut h, true);
    h.press(KeyCode::Escape);
    h.wait_for(&report, SCREEN);
    assert!(h.focus_in_pause_menu());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_settings_over_the_pause_menu_leave_no_hotbar_beneath_their_hints() {
    let small = Options {
        width: 800,
        height: 600,
        ..default()
    };
    let mut h = enter_world_with(GameFolder::new().with_world("Hints"), "Hints", small);
    h.press(KeyCode::Escape);
    h.wait_for(&pause_menu(), SCREEN);
    h.click(&button("settings.title"));
    h.wait_for(&L::role_lang(Role::Tab, "settings.controls"), SCREEN);

    let hints = h.get(&L::marker::<HintBar>().within(L::marker::<SettingsRoot>()));
    let mut hud = h.find(&L::marker::<Hotbar>());
    hud.extend(h.find(&L::marker::<InventoryCell>()));
    let world = h.world();
    let bar = rect(world, hints);
    for entity in hud {
        let overlap = rect(world, entity).intersect(bar);
        assert!(overlap.is_empty(), "{entity} shows beneath the hints");
    }
    assert!(!h.is_visible(&L::marker::<HudBottom>()));

    h.press(KeyCode::Escape);
    h.press(KeyCode::Escape);
    assert!(h.is_visible(&L::marker::<HudBottom>()));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_pause_menu_resumes_saves_and_leaves() {
    let mut h = enter_world(GameFolder::new().with_world("Pause"), "Pause");
    h.press(KeyCode::Escape);
    h.wait_for(&button("pause.back"), SCREEN);
    h.snapshot("pause");
    h.click(&button("pause.back"));
    assert!(!h.is_visible(&button("pause.back")));

    let player = h
        .folder()
        .join(SAVE_PATH)
        .join("Pause/players")
        .join(format!("{}.ron", solo_player_id()));
    let meta = h.folder().join(SAVE_PATH).join("Pause/world.ron");
    let written = || fs::metadata(&meta).unwrap().modified().unwrap();
    let seeded = written();

    // The settings open over the game, which goes on beneath them
    h.press(KeyCode::Escape);
    let save = h.get(&button("pause.save_now"));
    let surface = |h: &Harness| h.world().get::<BackgroundColor>(save).unwrap().0;
    h.hover(&button("pause.save_now"));
    h.frames(1);
    assert_eq!(surface(&h), theme::raise_hover());
    h.click(&button("settings.title"));
    h.wait_for(&L::role_lang(Role::Tab, "settings.controls"), SCREEN);
    assert!(is_in(h.world(), GameState::Game));
    assert!(*h.world().resource::<UIMode>() == UIMode::Opened);
    // The buttons of the pause menu beneath them are out of the cursor's reach
    h.hover(&button("pause.save_now"));
    h.frames(1);
    assert_eq!(surface(&h), theme::raise());
    // A key bound in the settings does not also do what it does in the game
    h.click(&L::role(
        Role::Button,
        &crate::i18n::trf(
            "controls.slot.secondary",
            &[("action", &crate::i18n::tr("action.jump"))],
        ),
    ));
    h.wait_for(&L::lang(PRESS_A_KEY), SCREEN);
    h.press(KeyCode::KeyE);
    h.wait_for(
        &L::text("E").within(L::row(crate::i18n::tr("action.jump"))), // hygiene: the key the test pressed
        SCREEN,
    );
    assert!(!h.is_visible(&L::marker::<InventoryRoot>()));
    h.press(KeyCode::Delete);
    h.click(&L::role_lang(Role::Tab, "settings.audio"));
    h.wait_for(&L::role_lang(Role::Slider, "audio.master"), SCREEN);
    // Escape closes the settings, and only them
    h.press(KeyCode::Escape);
    assert!(!h.is_visible(&L::marker::<SettingsRoot>()));
    h.frames(2);
    assert!(h.is_visible(&button("pause.back")));
    h.click(&button("pause.back"));
    // No click on the settings reached the "Save now" beneath them
    assert!(!player.exists());
    h.press(KeyCode::Escape);
    save_now_says_when_the_world_is_saved(&mut h, &player, &written, seeded);
    save_and_quit_shows_saving_until_the_world_is_saved(&mut h, written);
}

/// Holds the end of the thread of the local server, which still saves and stops as it would,
/// until the sender returned is used: the world of a test is saved in a few milliseconds, sooner
/// than the frames of a check.
pub(super) fn hold_the_local_server(h: &mut Harness) -> Sender<()> {
    let (release, wait) = channel::<()>();
    let mut local_server = h.world_mut().resource_mut::<LocalServerHandle>();
    let server = local_server.0.take().expect("the local server runs");
    local_server.0 = Some(std::thread::spawn(move || {
        let result = server.join().unwrap_or(Ok(()));
        let _ = wait.recv();
        result
    }));
    release
}

/// Save and quit keeps the game going behind the pause menu while the world is written: every
/// button is disabled, the leaving one reads "Saving...", and neither Escape nor a click closes
/// the menu of a game that is ending. The title opens once the local server stopped, with no
/// error.
fn save_and_quit_shows_saving_until_the_world_is_saved(
    h: &mut Harness,
    written: impl Fn() -> SystemTime,
) {
    let release = hold_the_local_server(h);
    let before = written();
    h.click(&button("pause.save_quit"));
    h.frames(1);
    assert!(h.is_visible(&L::lang(SAVING).within(pause_menu())));
    assert_eq!(h.game_state(), GameState::Game);
    let world = h.world_mut();
    let disabled: Vec<bool> = world
        .query_filtered::<Has<InteractionDisabled>, Or<(With<PauseButton>, With<FriendsButton>)>>()
        .iter(world)
        .collect();
    // every button of the menu waits, the Friends one too
    assert!(!disabled.is_empty());
    assert!(disabled.iter().all(|&disabled| disabled), "{disabled:?}");

    h.press(KeyCode::Escape);
    h.click(&button("pause.back"));
    assert!(h.is_visible(&pause_menu()));
    assert!(h.is_visible(&L::lang(SAVING).within(pause_menu())));
    assert_eq!(h.game_state(), GameState::Game);

    release.send(()).unwrap();
    h.wait_until("the menus", SERVER, |w| {
        is_in(w, GameState::Menu) && *w.resource::<State<MenuState>>().get() != MenuState::Disabled
    });
    assert!(written() > before);
    assert!(h.world().resource::<LocalServerHandle>().0.is_none());
    assert_eq!(h.menu_state(), MenuState::Main);
}

/// Save now reads "Saving..." and is disabled until the world is written, then says so in a
/// toast. The player is written at once by the tick and world.ron a little later, on another
/// thread, before the chunks: both are on disk by the time the toast shows.
fn save_now_says_when_the_world_is_saved(
    h: &mut Harness,
    player: &Path,
    written: &impl Fn() -> SystemTime,
    seeded: SystemTime,
) {
    let state = L::marker::<SaveStateLine>().within(pause_menu());
    h.click(&button("pause.save_now"));
    let saving = h.get(&button(SAVING));
    assert!(h.world().get::<InteractionDisabled>(saving).is_some());
    let saved = L::role_lang(Role::Status, WORLD_SAVED);
    h.wait_for(&saved, SERVER);
    // the state of the save beside the button says it is fresh
    h.frames(2);
    assert_eq!(h.text_of(&state), SaveState::Saved(Duration::ZERO).text());
    h.snapshot("world saved");
    let toast = h.get(&saved);
    assert!(player.exists());
    assert!(written() > seeded);
    let save = h.get(&button("pause.save_now"));
    assert_eq!(save, saving);
    assert!(h.world().get::<InteractionDisabled>(save).is_none());
    assert_eq!(h.focused(), save);

    // and again from the keyboard
    h.press(KeyCode::Enter);
    let start = Instant::now();
    while h.find(&saved).iter().all(|&found| found == toast) {
        assert!(start.elapsed() < scaled(SERVER), "no second toast");
        h.frames(1);
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_pause_menu_of_a_server_disconnects_back_to_its_card() {
    let (addr, server) = spawn_test_server("Local test");
    let ip = format!("127.0.0.1:{}", addr.port());
    let folder = GameFolder::new().with_servers(&[("Local test", &ip)]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Local test");
    h.wait_for_game_state(GameState::Game, SERVER);

    // A server is not the player's to save
    h.press(KeyCode::Escape);
    h.wait_for(&button("pause.disconnect").within(pause_menu()), SCREEN);
    assert!(!h.is_visible(&button("pause.save_now")));
    assert!(!h.is_visible(&button("pause.save_quit")));
    assert!(h.find(&L::marker::<SaveStateLine>()).is_empty());
    // named after the server
    assert!(h.is_visible(&L::text("Local test").within(pause_menu()))); // hygiene: the name the test gave its server
    h.frames(2);
    h.assert_layout_sane();
    h.snapshot("pause_server");

    h.click(&button("pause.disconnect"));
    h.wait_until("the server list", SERVER, |w| {
        is_in(w, GameState::Menu) && *w.resource::<State<MenuState>>().get() == MenuState::Multi
    });
    h.frames(2);
    assert_eq!(selected_server(&mut h).as_deref(), Some("Local test"));
    assert_eq!(h.focus_label().as_deref(), Some("Local test"));
    let world = h.world_mut();
    let dialogs: Vec<Entity> = world
        .query::<(Entity, &AccessibilityNode)>()
        .iter(world)
        .filter(|(_, node)| node.role() == Role::Dialog)
        .map(|(entity, _)| entity)
        .collect();
    assert!(!dialogs.iter().any(|&dialog| is_shown(world, dialog)));

    // our `Exit` stopped the server
    let start = Instant::now();
    while !server.is_finished() {
        assert!(start.elapsed() < scaled(SERVER), "the server still runs");
        h.frames(1);
    }
    assert_eq!(server.join().unwrap(), Ok(()));
}

/// Runs frames until the app asked to exit, within `SERVER`.
#[track_caller]
fn wait_for_exit(h: &mut Harness) {
    let start = Instant::now();
    while !h.has_exited() {
        assert!(start.elapsed() < scaled(SERVER), "the app never quit");
        h.frames(1);
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn closing_the_window_in_a_world_saves_then_quits() {
    let mut h = enter_world(GameFolder::new().with_world("Close"), "Close");
    let meta = h.folder().join(SAVE_PATH).join("Close/world.ron");
    let written = || fs::metadata(&meta).unwrap().modified().unwrap();
    h.press(KeyCode::Escape);
    h.wait_for(&pause_menu(), SCREEN);
    let release = hold_the_local_server(&mut h);
    let before = written();
    h.click(&button("pause.save_quit"));
    // a close while the world is written waits for it too, with no confirmation
    h.request_close();
    assert!(h.is_visible(&L::lang(QUITTING_TITLE)));
    assert!(!h.has_exited());

    release.send(()).unwrap();
    wait_for_exit(&mut h);
    assert!(h.world().resource::<LocalServerHandle>().0.is_none());
    assert!(written() > before);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn closing_the_window_while_a_world_starts_waits_for_it() {
    let mut h = main_menu_with(GameFolder::new().with_world("Slow"));
    h.click(&L::lang("home.singleplayer"));
    h.play_world("Slow");
    h.wait_for_game_state(GameState::PreGameLoading, SCREEN);
    assert_eq!(h.game_state(), GameState::PreGameLoading);
    let release = hold_the_local_server(&mut h);
    h.request_close();
    let card = L::role_lang(Role::Dialog, QUITTING_TITLE);
    assert!(h.is_visible(&card));
    assert!(!h.has_exited());

    // the menus come back beneath the card, which no key reaches through
    h.wait_for_game_state(GameState::Menu, SCREEN);
    h.frames(3);
    assert!(h.is_visible(&card));
    let menu = h.menu_state();
    for key in [KeyCode::Tab, KeyCode::Enter, KeyCode::Escape] {
        h.press(key);
    }
    h.frames(2);
    assert_eq!(h.menu_state(), menu);
    assert_eq!(h.game_state(), GameState::Menu);
    assert!(!h.is_visible(&L::lang(QUIT_TITLE)));
    assert!(h.is_visible(&card));
    assert!(!h.has_exited());

    // the world is told to stop once it accepts the connection, and joined, not killed
    release.send(()).unwrap();
    wait_for_exit(&mut h);
    assert!(h.world().resource::<LocalServerHandle>().0.is_none());
}

/// The headline: the close button during gameplay, with no Save and quit first, saves the world
/// then quits.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn closing_the_window_during_gameplay_saves_then_quits() {
    let mut h = enter_world(GameFolder::new().with_world("Play"), "Play");
    let meta = h.folder().join(SAVE_PATH).join("Play/world.ron");
    let written = || fs::metadata(&meta).unwrap().modified().unwrap();
    let release = hold_the_local_server(&mut h);
    let before = written();
    h.request_close();
    assert!(h.is_visible(&L::role_lang(Role::Dialog, QUITTING_TITLE)));
    assert!(!h.has_exited());
    h.frames(3);
    assert!(!h.has_exited());

    release.send(()).unwrap();
    wait_for_exit(&mut h);
    assert!(h.world().resource::<LocalServerHandle>().0.is_none());
    assert!(written() > before);
}
