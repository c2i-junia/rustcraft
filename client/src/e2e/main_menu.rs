//! The main menu: its buttons lead to the other screens, the skin shows beside them, and quitting
//! asks first.

use std::time::{Duration, Instant};

use accesskit::Role;
use bevy::prelude::*;
use bevy::ui::{InteractionDisabled, UiGlobalTransform};

use super::harness::{Harness, Options, SCREEN, STARTUP};
use super::helpers::{main_menu, main_menu_with};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::constants::{INTERFACE_SETTINGS_PATH, PLAYER_NAME_PATH};
use crate::network::{hash_string_to_u64, CurrentPlayerProfile};
use crate::player::skin::built_in_skin_path;
use crate::ui::assets::TITLE_IMAGE_PATH;
use crate::ui::credits::Credits;
use crate::ui::menus::home::{current_build_label, version_label, VersionLabel, BENCH_LABEL};
use crate::ui::menus::multi::SERVERS_TITLE;
use crate::ui::menus::panorama::{Panorama, PanoramaBackground, PanoramaMaterial};
use crate::ui::menus::player_name::{
    PlayerNameInput, CHOOSE_NAME_TITLE, DEFAULT_PLAYER_NAME, PLAYER_NAME_TITLE,
};
use crate::ui::menus::settings::about::{AboutVersion, CREDITS_LABEL};
use crate::ui::menus::settings::interface::DEVELOPER_MODE;
use crate::ui::menus::settings::SettingsRoot;
use crate::ui::menus::skins::{SkinPreview, IMPORT_NOTE, SKINS_TITLE};
use crate::ui::menus::solo::WORLDS_TITLE;
use crate::ui::menus::MenuState;
use crate::ui::menus::{logo_zoom, side_gap, BUTTON_COLUMN_WIDTH, QUIT_TITLE, SKIN_SHIFT_VH};
use crate::ui::quit::QuittingCard;
use crate::ui::settings::InterfaceSettings;
use crate::ui::theme;
use crate::ui::widgets::dev_pill::DevPill;
use crate::ui::widgets::friends_button::{FriendsButton, FRIENDS_LABEL};
use crate::ui::widgets::hints::HintBar;

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_skin_shows_beside_the_buttons_and_fits_every_window() {
    let folder = GameFolder::new().with_file("skin.ron", "(skin: BuiltIn(\"Sailor\"))");
    let mut h = main_menu_with(folder);
    h.wait_for_ui_images();
    for (width, height) in [(800, 600), (1280, 720), (1920, 1080), (2560, 1440)] {
        h.resize(width, height);
        h.frames(5);
        h.snapshot("home");
        let window = Rect::from_corners(Vec2::ZERO, Vec2::new(width as f32, height as f32));
        let preview = h.rect_of(&L::marker::<SkinPreview>());
        let skin = h.rect_of(&L::role_lang(Role::Button, SKINS_TITLE));
        let top = h.rect_of(&L::role_lang(Role::Button, "home.singleplayer"));
        let bottom = h.rect_of(&L::role_lang(Role::Button, "home.quit"));
        let hints = h.rect_of(&L::marker::<HintBar>());
        let name = h.rect_of(&L::role(Role::Button, "Tester"));
        let at = format!("at {width}x{height}");
        assert!(
            window.contains(preview.min) && window.contains(skin.max),
            "{at}"
        );
        // beside the column, in the middle of the window, and level with it but for its shift
        // down
        assert!(
            (top.center().x - width as f32 / 2.0).abs() < 2.0,
            "{top:?} {at}"
        );
        assert!(top.max.x < preview.min.x, "{top:?} and {preview:?} {at}");
        // in the middle of the room right of the column (#202)
        let gap = side_gap() * h.world().resource::<UiScale>().0;
        let room_middle = (top.max.x + gap + width as f32) / 2.0;
        assert!(
            (preview.center().x - room_middle).abs() < 2.0,
            "{preview:?} {room_middle} {at}"
        );
        let skin_middle = (name.min.y + skin.max.y) / 2.0;
        let column_middle = (top.min.y + bottom.max.y) / 2.0;
        let shift = SKIN_SHIFT_VH * height as f32 / 100.0;
        assert!(
            (skin_middle - column_middle - shift).abs() < 2.0,
            "{skin_middle} {column_middle} {at}"
        );
        assert!(
            name.max.y <= preview.min.y && preview.max.y <= skin.min.y,
            "{at}"
        );
        assert!(name.min.y > logo_bottom(&mut h), "{name:?} {at}");
        assert!(
            skin.max.y < hints.min.y && bottom.max.y < hints.min.y,
            "{at}"
        );
    }

    // Tab reaches the button, and the preview follows a change of skin
    h.resize(1280, 720);
    while h.focus_label().as_deref() != Some(crate::i18n::tr(SKINS_TITLE)) {
        h.press(KeyCode::Tab);
    }
    h.press(KeyCode::Enter);
    h.wait_for(&L::lang(IMPORT_NOTE), SCREEN);
    h.click(&L::text("Miner"));
    h.frames(2);
    h.press(KeyCode::Escape);
    h.wait_for(&L::lang("home.singleplayer"), SCREEN);
    h.wait_for_ui_images();
    h.frames(5);
    h.snapshot("home_as_a_miner");
    let world = h.world_mut();
    let miner: Handle<Image> = world
        .resource::<AssetServer>()
        .load(built_in_skin_path("Miner"));
    let worn = world
        .query_filtered::<&MeshMaterial3d<StandardMaterial>, With<Mesh3d>>()
        .iter(world)
        .next()
        .expect("the model")
        .0
        .clone();
    let worn = world
        .resource::<Assets<StandardMaterial>>()
        .get(&worn)
        .unwrap();
    assert_eq!(worn.base_color_texture.as_ref(), Some(&miner));
}

/// The panorama of a world turns under the main menu, and is gone from the other screens
/// (#209).
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_panorama_turns_under_the_main_menu_only() {
    let options = Options {
        real_panorama: true,
        ..Options::default()
    };
    let mut h = Harness::start(GameFolder::new(), options);
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.wait_until("the panorama", STARTUP, |w| {
        let mut shown = w
            .try_query_filtered::<(), With<MaterialNode<PanoramaMaterial>>>()
            .unwrap();
        shown.iter(w).next().is_some()
    });
    let yaw = h.world().resource::<Panorama>().yaw;
    h.frames(10);
    assert_ne!(
        h.world().resource::<Panorama>().yaw,
        yaw,
        "the panorama turns"
    );

    h.click(&L::lang("home.singleplayer"));
    h.wait_for(&L::lang(WORLDS_TITLE), SCREEN);
    h.frames(2);
    let world = h.world_mut();
    let panoramas = world
        .query_filtered::<(), With<PanoramaBackground>>()
        .iter(world)
        .count();
    assert_eq!(panoramas, 0);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn closing_the_window_in_the_menus_quits_at_once() {
    let mut h = main_menu();
    h.request_close();
    assert!(h.has_exited());
    assert!(h.find(&L::marker::<QuittingCard>()).is_empty());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn escape_asks_before_quitting_with_cancel_focused() {
    let mut h = main_menu();
    h.press(KeyCode::Escape);
    h.wait_for(&L::lang(QUIT_TITLE), SCREEN);
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("common.cancel"))
    );
    assert!(!h.has_exited());
    // opened from the keyboard, the dialog shows where Enter goes
    h.frames(1);
    let cancel = h.get(&L::role_lang(Role::Button, "common.cancel"));
    assert_eq!(
        h.world().get::<Outline>(cancel).unwrap().color,
        theme::accent()
    );
    // and its own key hints, in place of the menu's
    let hints = L::marker::<HintBar>();
    assert_eq!(h.text_of(&hints), "Tab Move Enter Select Esc Cancel");

    // Escape closes the dialog, and the same key does not open it again
    h.press(KeyCode::Escape);
    assert!(!h.is_visible(&L::lang(QUIT_TITLE)));
    h.frames(2);
    assert!(!h.is_visible(&L::lang(QUIT_TITLE)), "the dialog reopened");
    assert!(!h.has_exited());
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("home.singleplayer"))
    );
    assert!(
        h.text_of(&hints).ends_with("Esc Quit"),
        "{}",
        h.text_of(&hints)
    );

    // The keypad Enter on Cancel closes it too
    h.press(KeyCode::Escape);
    h.wait_for(&L::lang(QUIT_TITLE), SCREEN);
    h.press(KeyCode::NumpadEnter);
    h.frames(2);
    assert!(!h.is_visible(&L::lang(QUIT_TITLE)));
    assert!(!h.has_exited());

    // The Quit game button asks too, and Tab then Enter quits
    h.click(&L::lang("home.quit"));
    h.wait_for(&L::lang(QUIT_TITLE), SCREEN);
    assert!(!h.has_exited());
    h.press(KeyCode::Tab);
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("home.quit_confirm"))
    );
    h.press(KeyCode::Enter);
    h.frames(2);
    assert!(h.has_exited());
}

/// The version of the main menu is a button: it opens the settings on their About tab, whose
/// Credits button rolls the credits over them; Escape leaves the credits alone, then the settings.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_version_opens_about_whose_credits_roll_until_escape() {
    for (width, height) in [(1280, 720), (800, 600)] {
        let mut h = main_menu();
        h.resize(width, height);
        h.snapshot("menu");
        h.click_when_ready(&L::role(Role::Button, &current_build_label()));
        h.wait_for(&L::marker::<AboutVersion>(), SCREEN);
        assert_eq!(h.menu_state(), MenuState::Settings);
        assert!(h.is_visible(&L::role_lang(Role::TabPanel, "settings.tab.about")));
        // the same version as the main menu says
        let about = h.text_of(&L::marker::<AboutVersion>());
        assert!(about.contains(&current_build_label()), "{about:?}");
        h.frames(2);
        h.snapshot("about");
        h.assert_layout_sane();

        h.click(&L::role_lang(Role::Button, CREDITS_LABEL));
        h.wait_for(&L::marker::<Credits>(), SCREEN);
        // no key reaches the settings under them
        for key in [KeyCode::Tab, KeyCode::ArrowLeft, KeyCode::Enter] {
            h.press(key);
        }
        h.frames(2);
        assert!(h.is_visible(&L::marker::<AboutVersion>()));
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            h.frames(5);
        }
        h.snapshot("credits");

        h.press(KeyCode::Escape);
        h.frames(2);
        assert!(h.find(&L::marker::<Credits>()).is_empty());
        assert_eq!(
            h.menu_state(),
            MenuState::Settings,
            "Escape closed the settings"
        );
        assert_eq!(
            h.focus_label().as_deref(),
            Some(crate::i18n::tr(CREDITS_LABEL))
        );
        // the settings opened next start on their first tab again
        h.press(KeyCode::Escape);
        h.wait_for(&L::lang("home.singleplayer"), SCREEN);
        h.click(&L::lang("home.settings"));
        h.wait_for(&L::marker::<SettingsRoot>(), SCREEN);
        h.frames(2);
        assert!(h.find(&L::marker::<AboutVersion>()).is_empty());
    }
}

/// The tools of those who build the game stay out of a player's way: the bench is offered only
/// once the developer mode is turned on in the settings, which is saved.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_bench_is_offered_only_in_the_developer_mode() {
    let folder = GameFolder::new();
    let mut h = main_menu_with(folder.clone());
    let bench = || L::role_lang(Role::Button, BENCH_LABEL);
    h.frames(2);
    assert!(h.find(&bench()).is_empty());
    assert!(h.find(&L::marker::<DevPill>()).is_empty());

    h.click(&L::lang("home.settings"));
    h.wait_for(&L::marker::<SettingsRoot>(), SCREEN);
    h.click(&L::role_lang(Role::Tab, "settings.interface"));
    let mode = || L::role_lang(Role::RadioGroup, DEVELOPER_MODE);
    h.wait_for(&mode(), SCREEN);
    h.snapshot("interface");
    h.click(&L::role_lang(Role::RadioButton, "common.on").within(mode()));
    h.wait_until("the developer mode", SCREEN, |w| {
        w.resource::<InterfaceSettings>().developer_mode
    });
    h.press(KeyCode::Escape);
    h.wait_for(&bench(), SCREEN);
    h.frames(2);
    h.snapshot("menu_in_developer_mode");
    h.assert_layout_sane();
    h.click(&bench());
    h.wait_until("the bench", SCREEN, |w| {
        *w.resource::<State<MenuState>>().get() == MenuState::Bench
    });
    drop(h);

    // kept for the next start, and turned off again the bench goes
    let mut h = main_menu_with(folder);
    h.wait_for(&bench(), SCREEN);
    h.click(&L::lang("home.settings"));
    h.wait_for(&L::marker::<SettingsRoot>(), SCREEN);
    h.click(&L::role_lang(Role::Tab, "settings.interface"));
    h.wait_for(&mode(), SCREEN);
    h.click(&L::role_lang(Role::RadioButton, "common.off").within(mode()));
    h.wait_until("the developer mode off", SCREEN, |w| {
        !w.resource::<InterfaceSettings>().developer_mode
    });
    h.press(KeyCode::Escape);
    h.wait_for(&L::lang("home.singleplayer"), SCREEN);
    h.frames(2);
    assert!(h.find(&bench()).is_empty());
    let saved = std::fs::read_to_string(h.folder().join(INTERFACE_SETTINGS_PATH)).unwrap();
    let saved: InterfaceSettings = ron::from_str(&saved).unwrap();
    assert!(!saved.developer_mode);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_keyboard_alone_opens_a_screen() {
    let mut h = main_menu();
    h.frames(2);
    let ring = |h: &mut Harness, label: &str| {
        let button = h.get(&L::role(Role::Button, label));
        h.world().get::<Outline>(button).unwrap().color
    };
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("home.singleplayer"))
    );
    assert_eq!(
        ring(&mut h, crate::i18n::tr("home.singleplayer")),
        Color::NONE
    );

    // the arrows walk the column, then go across to the skin
    for (key, label) in [
        (KeyCode::ArrowDown, crate::i18n::tr("home.multiplayer")),
        (KeyCode::ArrowDown, crate::i18n::tr("home.content")),
        (KeyCode::ArrowDown, crate::i18n::tr("home.settings")),
        (KeyCode::ArrowRight, crate::i18n::tr("home.quit")),
        (KeyCode::ArrowRight, crate::i18n::tr(SKINS_TITLE)),
        (KeyCode::ArrowLeft, crate::i18n::tr("home.quit")),
        (KeyCode::ArrowUp, crate::i18n::tr("home.content")),
    ] {
        h.press(key);
        assert_eq!(h.focus_label().as_deref(), Some(label), "after {key:?}");
    }
    // Tab takes them in the order they read
    h.press(KeyCode::Tab);
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("home.settings"))
    );
    h.press(KeyCode::Tab);
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("home.quit"))
    );
    h.press(KeyCode::Tab);
    assert_eq!(h.focus_label().as_deref(), Some("Tester"));
    h.press(KeyCode::Tab);
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr(SKINS_TITLE))
    );
    // then the corners: the Friends button, and the version, which is a button too
    h.press(KeyCode::Tab);
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr(FRIENDS_LABEL))
    );
    h.press(KeyCode::Tab);
    assert_eq!(h.focus_label(), Some(current_build_label()));
    // and the arrows reach the Friends button from the skin's side
    h.tab_until(crate::i18n::tr(SKINS_TITLE), 10);
    h.press(KeyCode::ArrowUp);
    h.press(KeyCode::ArrowUp);
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr(FRIENDS_LABEL))
    );
    h.tab_until(crate::i18n::tr(SKINS_TITLE), 10);
    h.key_down(KeyCode::ShiftLeft);
    for _ in 0..3 {
        h.press(KeyCode::Tab);
    }
    h.key_up(KeyCode::ShiftLeft);
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("home.settings"))
    );
    assert_eq!(
        ring(&mut h, crate::i18n::tr("home.settings")),
        theme::accent()
    );

    h.press(KeyCode::Enter);
    h.wait_for(&L::lang("settings.controls"), SCREEN);
    assert_eq!(h.menu_state(), MenuState::Settings);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_main_menu_shows_the_version_and_the_key_hints() {
    let mut h = main_menu();
    // found by what it is, whatever the build adds after the version
    let version = L::marker::<VersionLabel>();
    assert!(h.is_visible(&version));
    let text = h.text_of(&version);
    let shown = version_label(env!("CARGO_PKG_VERSION"));
    assert!(
        text.starts_with(&shown),
        "{text:?} does not start with {shown}"
    );
    let center = h.center_of(&version);
    // at the right end of the bar of the key hints
    let hints = h.rect_of(&L::marker::<HintBar>());
    assert!(center.x > 1280.0 * 3.0 / 4.0, "the version is at {center}");
    assert!(
        (center.y - hints.center().y).abs() < 2.0,
        "the version is at {center}"
    );
    assert!(h.is_visible(&L::lang("keycap.Esc").within(L::marker::<HintBar>())));
    // the Friends button is in the top-right corner, clear of the logo's row of buttons
    let friends = h.rect_of(&L::marker::<FriendsButton>());
    let top = h.rect_of(&L::role_lang(Role::Button, "home.singleplayer"));
    assert!(
        friends.min.x > top.max.x && friends.max.y < top.min.y,
        "{friends:?} {top:?}"
    );
    h.assert_layout_sane();
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn two_harnesses_run_side_by_side() {
    let mut first = main_menu();
    let mut second = main_menu();
    first.click(&L::lang("home.settings"));
    second.click(&L::lang("home.multiplayer"));
    first.wait_for(&L::lang("settings.controls"), SCREEN);
    second.wait_for(&L::lang(SERVERS_TITLE), SCREEN);
    assert_eq!(first.menu_state(), MenuState::Settings);
    assert_eq!(second.menu_state(), MenuState::Multi);
    assert_ne!(first.folder(), second.folder());
}

/// Where the title image of the main menu is.
fn logo_rect(h: &mut Harness) -> Rect {
    let world = h.world_mut();
    let title: Handle<Image> = world.resource::<AssetServer>().load(TITLE_IMAGE_PATH);
    world
        .query::<(&ImageNode, &ComputedNode, &UiGlobalTransform)>()
        .iter(world)
        .find(|(node, ..)| node.image.id() == title.id())
        .map(|(_, node, transform)| Rect::from_center_size(transform.translation, node.size()))
        .expect("the logo")
}

fn logo_bottom(h: &mut Harness) -> f32 {
    logo_rect(h).max.y
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_logo_and_the_buttons_share_the_middle_of_the_window() {
    let full_hd = Options {
        width: 1920,
        height: 1080,
        ..default()
    };
    let mut h = Harness::start(GameFolder::new(), full_hd);
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.wait_for_ui_images();
    h.frames(1);
    let logo = logo_rect(&mut h);
    let wide = h.rect_of(&L::role_lang(Role::Button, "home.singleplayer"));
    let settings = h.rect_of(&L::role_lang(Role::Button, "home.settings"));
    let quit = h.rect_of(&L::role_lang(Role::Button, "home.quit"));
    assert!((logo.center().x - 960.0).abs() < 1.0, "{logo:?}");
    assert!((wide.center().x - 960.0).abs() < 1.0, "{wide:?}");
    assert!(logo.max.y < wide.min.y);
    // the column is as wide at every scale of the UI, and the last row is two halves of it
    assert!(
        (wide.width() - BUTTON_COLUMN_WIDTH * 1.5).abs() < 1.0,
        "{wide:?}"
    );
    assert!((settings.min.x - wide.min.x).abs() < 1.0 && (quit.max.x - wide.max.x).abs() < 1.0);
    assert!((settings.width() - quit.width()).abs() < 1.0);
}

/// The logo of the main menu shows each pixel of its image as a square of the screen, all of
/// the same whole size, at every size of the window and scale of the UI (#218). Saved with
/// `UI_SNAPSHOTS=1`, as `title_*`, to look at.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_logo_is_sharp_at_every_size() {
    let mut h = Harness::start(GameFolder::new(), Options::default());
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.wait_for_ui_images();
    let texels = {
        let world = h.world_mut();
        let title: Handle<Image> = world.resource::<AssetServer>().load(TITLE_IMAGE_PATH);
        world
            .resource::<Assets<Image>>()
            .get(&title)
            .unwrap()
            .size()
    };
    for (width, height) in [
        (800, 600),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
    ] {
        h.resize(width, height);
        h.frames(3);
        let logo = logo_rect(&mut h);
        let zoom = logo_zoom(texels.x, h.world().resource::<UiScale>().0);
        let expected = (texels * zoom).as_vec2();
        assert_eq!(logo.size(), expected, "{width}x{height}");
        assert_eq!(logo.min, logo.min.round(), "{width}x{height}: {logo:?}");
        h.hold_the_main_menu_still();
        h.snapshot("title");
    }
}

/// The name saved in the game folder of `h`.
fn saved_name(h: &Harness) -> Option<String> {
    std::fs::read_to_string(h.folder().join(PLAYER_NAME_PATH)).ok()
}

/// A client started as on a first launch: no name given.
fn first_launch(folder: GameFolder) -> Harness {
    let options = Options {
        player_name: None,
        ..Options::default()
    };
    let mut h = Harness::start(folder, options);
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_first_launch_asks_for_a_name_and_saves_it() {
    let mut h = first_launch(GameFolder::new());
    let dialog = || L::role_lang(Role::Dialog, CHOOSE_NAME_TITLE);
    h.wait_for(&dialog(), SCREEN);
    h.frames(2);
    h.snapshot("choose_your_name");
    let save = h.get(&L::role_lang(Role::Button, "common.save").within(dialog()));
    assert!(h.world().get::<InteractionDisabled>(save).is_some());

    h.type_text("Steve");
    h.frames(2);
    assert!(h.world().get::<InteractionDisabled>(save).is_none());
    h.press(KeyCode::Enter);
    h.frames(3);

    assert!(!h.is_visible(&dialog()));
    assert_eq!(h.world().resource::<CurrentPlayerProfile>().name, "Steve");
    assert!(h.is_visible(&L::role(Role::Button, "Steve")));
    assert!(saved_name(&h).unwrap().contains("\"Steve\""));
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("home.singleplayer"))
    );
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_first_launch_dismissed_plays_as_player_and_saves_nothing() {
    let mut h = first_launch(GameFolder::new());
    h.wait_for(&L::role_lang(Role::Dialog, CHOOSE_NAME_TITLE), SCREEN);
    h.press(KeyCode::Escape);
    h.frames(3);
    assert!(!h.is_visible(&L::role_lang(Role::Dialog, CHOOSE_NAME_TITLE)));
    assert_eq!(
        h.world().resource::<CurrentPlayerProfile>().name,
        DEFAULT_PLAYER_NAME
    );
    assert_eq!(saved_name(&h), None);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_saved_name_is_used_without_asking() {
    let folder = GameFolder::new().with_file(PLAYER_NAME_PATH, "(name: \"Alex\")");
    let mut h = first_launch(folder);
    h.frames(5);
    assert!(h
        .find(&L::role_lang(Role::Dialog, CHOOSE_NAME_TITLE))
        .is_empty());
    assert_eq!(h.world().resource::<CurrentPlayerProfile>().name, "Alex");
    assert!(h.is_visible(&L::role(Role::Button, "Alex")));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_name_given_on_the_command_line_wins_over_the_saved_one() {
    let folder = GameFolder::new().with_file(PLAYER_NAME_PATH, "(name: \"Alex\")");
    let h = main_menu_with(folder);
    assert_eq!(h.world().resource::<CurrentPlayerProfile>().name, "Tester");
    assert!(saved_name(&h).unwrap().contains("\"Alex\""));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_name_button_changes_the_name() {
    let mut h = main_menu();
    h.click(&L::role(Role::Button, "Tester"));
    let dialog = || L::role_lang(Role::Dialog, PLAYER_NAME_TITLE);
    h.wait_for(&dialog(), SCREEN);
    h.frames(2);
    assert_eq!(h.value_of::<PlayerNameInput>(), "Tester");
    let save = h.get(&L::role_lang(Role::Button, "common.save").within(dialog()));
    assert!(h.world().get::<InteractionDisabled>(save).is_some());

    h.type_text("Notch");
    h.frames(2);
    h.press(KeyCode::Enter);
    h.frames(3);

    assert!(!h.is_visible(&dialog()));
    let profile = h.world().resource::<CurrentPlayerProfile>();
    assert_eq!(profile.name, "Notch");
    assert_eq!(profile.id, hash_string_to_u64("Notch"));
    assert!(h.is_visible(&L::role(Role::Button, "Notch")));
    assert!(saved_name(&h).unwrap().contains("\"Notch\""));
}
