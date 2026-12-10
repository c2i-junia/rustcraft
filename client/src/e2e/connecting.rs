//! The connecting card: its steps and progress, Cancel and Escape back to the list; the error
//! card of a session that failed, Try again and Back.

use accesskit::Role;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::thread::JoinHandle;
use web_time::{Duration, Instant};

use bevy::input::keyboard::KeyCode;
use bevy::prelude::*;
use bevy::text::{FontSource, TextLayoutInfo};
use bevy::ui::InteractionDisabled;
use bevy_renet::netcode::NetcodeClientTransport;
use bevy_renet::RenetClient;

use shared::players::Player;
use shared::world::world_position_to_chunk_position;
use shared::{GameFolderPaths, GameServerConfig};

use super::harness::{scaled, Harness, Options, SCREEN, SERVER, STARTUP};
use super::locator::{is_inside, Locator as L};
use super::multi::selected_server;
use super::pause::hold_the_local_server;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::solo::selected_world;
use crate::constants::SAVE_PATH;
use crate::network::pump::NetworkPump;
use crate::network::session::{
    chunks_around, ConnectStep, ConnectTimeout, ConnectWatch, SessionEnd, CONNECT_TIMEOUT,
};
use crate::network::status::{query_status, ServerStatus, StatusProbe};
use crate::network::{TargetServer, TargetServerState};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::menus::connect_error::TRY_AGAIN;
use crate::ui::menus::connecting::{ConnectingCard, CLOSING_LAST_WORLD};
use crate::ui::menus::MenuState;
use crate::ui::widgets::dialog::DialogPanel;
use crate::world::arrival::ArrivalCover;
use crate::world::ClientWorldMap;

/// A server of the world `world` on this computer, on its own thread, in a folder of its own
/// deleted once it stops. A solo server, which any client's `Exit` stops: a dedicated server
/// stops only with its process.
pub(super) fn spawn_test_server(world: &str) -> (SocketAddr, JoinHandle<Result<(), String>>) {
    let folder = GameFolder::new();
    let (socket, status) = server::acquire_local_socket_pair(IpAddr::V4(Ipv4Addr::LOCALHOST))
        .expect("the sockets of the server");
    let addr = socket.local_addr().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: folder.path().to_path_buf(),
        assets_folder_path: folder.path().join("assets"),
    };
    let config = GameServerConfig {
        world_name: world.to_string(),
        is_solo: true,
        solo_host: None,
        saves: None,
        max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
        auth: Default::default(),
        content: Default::default(),
        mods: Default::default(),
    };
    let server = std::thread::spawn(move || {
        let _folder = folder;
        server::init_with_status(socket, status, config, paths)
    });
    (addr, server)
}

/// A dedicated server of the world `world` on this computer, on its own thread, in a folder of
/// its own where `lists` gives the content of files written first (its operators, bans and
/// whitelist). It stops only with the process.
pub(super) fn spawn_dedicated_server(world: &str, lists: &[(&str, &str)]) -> SocketAddr {
    let folder = GameFolder::new();
    for (file, content) in lists {
        fs::write(folder.path().join(file), content).expect("a list of the server");
    }
    let (socket, status) = server::acquire_local_socket_pair(IpAddr::V4(Ipv4Addr::LOCALHOST))
        .expect("the sockets of the server");
    let addr = socket.local_addr().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: folder.path().to_path_buf(),
        assets_folder_path: folder.path().join("assets"),
    };
    let config = GameServerConfig {
        world_name: world.to_string(),
        is_solo: false,
        solo_host: None,
        saves: None,
        max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
        auth: Default::default(),
        content: Default::default(),
        mods: Default::default(),
    };
    std::thread::spawn(move || {
        let _folder = folder;
        server::init_with_status(socket, status, config, paths)
    });
    addr
}

/// A game folder with the server `Nowhere`, on the discard port, where nothing answers.
fn nowhere() -> GameFolder {
    GameFolder::new().with_servers(&[("Nowhere", "127.0.0.1:9")])
}

/// A client joining `Nowhere` from the server list, on the connecting card.
#[track_caller]
fn join_nowhere() -> Harness {
    let mut h = Harness::start(nowhere(), Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Nowhere");
    h.wait_for_game_state(GameState::PreGameLoading, SCREEN);
    h
}

/// No connection is open, in the world or lent to the pump between two frames.
#[track_caller]
fn assert_no_connection(world: &World) {
    assert!(!world.contains_resource::<NetcodeClientTransport>());
    let lent = world.resource::<NetworkPump>();
    assert!(lent.with_lent(|client| client.is_none()));
}

/// The error card titled `title`.
fn error_card(title: &str) -> L {
    L::role(Role::Dialog, title)
}

/// The title `title` of the connecting card.
fn card_title(title: &str) -> L {
    L::text(title).within(L::marker::<ConnectingCard>())
}

/// The chunk of the local player.
#[track_caller]
fn player_chunk(h: &mut Harness) -> IVec3 {
    let world = h.world_mut();
    let player = world
        .query_filtered::<&Transform, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap();
    world_position_to_chunk_position(player.translation)
}

/// The chunks within one chunk of `center`.
fn cube(center: IVec3) -> impl Iterator<Item = IVec3> {
    (-1..=1).flat_map(move |x| {
        (-1..=1).flat_map(move |y| (-1..=1).map(move |z| center + IVec3::new(x, y, z)))
    })
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_connecting_card_is_drawn_on_its_first_frame() {
    let mut h = join_nowhere();
    h.frames(1);
    assert!(h.is_visible(&L::role_lang(Role::Button, "common.cancel")));
    assert!(h.is_visible(&card_title("Joining \"Nowhere\"")));
    // laid out once: no font still loading would move its text later, on the card or in the
    // hint bar
    let world = h.world_mut();
    // the card, kept over the first frames of the game, and the hint bar
    let screens: Vec<Entity> = world
        .query::<(Entity, Option<&DespawnOnExit<GameState>>, Has<ArrivalCover>)>()
        .iter(world)
        .filter(|(_, exit, card)| {
            *card || exit.is_some_and(|exit| exit.0 == GameState::PreGameLoading)
        })
        .map(|(entity, _, _)| entity)
        .collect();
    let fonts: Vec<Handle<Font>> = world
        .query::<(Entity, &TextFont)>()
        .iter(world)
        .filter(|(entity, _)| {
            screens
                .iter()
                .any(|&screen| is_inside(world, *entity, screen))
        })
        .map(|(_, font)| match &font.font {
            FontSource::Handle(handle) => handle.clone(),
            other => panic!("a font that is not an asset: {other:?}"),
        })
        .collect();
    assert!(!fonts.is_empty());
    let assets = world.resource::<AssetServer>();
    for font in fonts {
        assert!(assets.is_loaded(&font), "{:?}", font.path());
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_connecting_card_shows_its_steps_and_cancel_or_escape_returns_to_the_server() {
    let mut h = join_nowhere();
    for text in ["127.0.0.1:9", "Connecting", "Loading chunks", "Spawning"] {
        h.wait_for(&L::text(text).within(L::marker::<ConnectingCard>()), SCREEN);
    }
    assert!(h.is_visible(&L::role_lang(
        Role::ProgressIndicator,
        "connecting.progress"
    )));
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("common.cancel"))
    );

    h.click(&L::role_lang(Role::Button, "common.cancel"));
    h.wait_for_game_state(GameState::Menu, SCREEN);
    h.frames(2);
    assert_eq!(h.menu_state(), MenuState::Multi);
    assert_eq!(selected_server(&mut h).as_deref(), Some("Nowhere"));
    assert_eq!(h.focus_label().as_deref(), Some("Nowhere"));

    // Escape cancels it too, and does not also leave the list
    h.join_server_card("Nowhere");
    h.wait_for_game_state(GameState::PreGameLoading, SCREEN);
    h.wait_for(&card_title("Joining \"Nowhere\""), SCREEN);
    h.press(KeyCode::Escape);
    h.wait_for_game_state(GameState::Menu, SCREEN);
    h.frames(2);
    assert_eq!(h.menu_state(), MenuState::Multi);
    assert_eq!(selected_server(&mut h).as_deref(), Some("Nowhere"));
    h.frames(3);
    assert_eq!(h.menu_state(), MenuState::Multi);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn cancel_returns_to_the_world_it_was_opening() {
    // `Survie` is the second card: the list does not focus it by default
    let hour = Duration::from_secs(60 * 60);
    let folder = GameFolder::new()
        .with_played_world("Recent", 0, hour)
        .with_played_world("Survie", 0, 24 * hour);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.click(&L::lang("home.singleplayer"));
    let survie = L::role(Role::ListItem, "Survie");
    h.wait_for(&survie, SCREEN);
    h.click(&survie);
    h.click(&L::role_lang(Role::Button, "worlds.play"));
    h.wait_for_game_state(GameState::PreGameLoading, SCREEN);
    assert!(h.is_visible(&card_title("Opening \"Survie\"")));
    assert!(h.is_visible(&L::lang("connecting.starting").within(L::marker::<ConnectingCard>())));

    h.click(&L::role_lang(Role::Button, "common.cancel"));
    h.wait_for_game_state(GameState::Menu, SCREEN);
    h.frames(2);
    assert_eq!(h.menu_state(), MenuState::Solo);
    assert_eq!(selected_world(&mut h).as_deref(), Some("Survie"));
    assert_eq!(h.focus_label().as_deref(), Some("Survie"));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_world_opens_once_the_chunks_around_the_player_are_loaded() {
    let mut h = Harness::start(GameFolder::new().with_world("Survie"), Options::default());
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.click(&L::lang("home.singleplayer"));
    h.play_world("Survie");
    h.wait_for_game_state(GameState::PreGameLoading, SCREEN);
    assert!(h.is_visible(&card_title("Opening \"Survie\"")));
    assert!(h.is_visible(&L::lang("connecting.starting").within(L::marker::<ConnectingCard>())));

    // the first frame of the game: the terrain around the player is already shown
    h.wait_for_game_state(GameState::Game, SERVER);
    let center = player_chunk(&mut h);
    let map = h.world().resource::<ClientWorldMap>();
    assert_eq!(chunks_around(&map.blocks, center, 1), (27, 27));
    assert!(crate::world::arrival::area_shown(map, center, 1));
    assert!(cube(center).any(|pos| {
        map.render
            .get(&crate::world::group_of(pos))
            .is_some_and(|r| r.has_solid())
    }));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_world_cancelled_while_loading_chunks_opens_again_from_nothing() {
    let mut h = Harness::start(GameFolder::new().with_world("Survie"), Options::default());
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.click(&L::lang("home.singleplayer"));
    h.play_world("Survie");
    h.wait_until("Loading chunks", SERVER, |w| {
        w.get_resource::<ConnectWatch>()
            .is_some_and(|watch| matches!(watch.step, ConnectStep::LoadingChunks { .. }))
    });
    // the cancelled world's server still saves when the world opens again
    let release = hold_the_local_server(&mut h);
    // Escape cancels on the frame it is pressed, before the game can be entered: a click takes
    // a frame more
    h.press(KeyCode::Escape);
    h.wait_for_game_state(GameState::Menu, SCREEN);
    // This checks the player and the replay. The cancel often lands before any chunk came in,
    // so that the chunks received are forgotten is proven by the unit test
    // `cancelling_the_loading_screen_forgets_the_chunks_it_received`.
    let map = h.world().resource::<ClientWorldMap>();
    assert_eq!(map.blocks.chunk_positions().count(), 0);
    assert!(map.render.is_empty());
    let world = h.world_mut();
    assert_eq!(
        world.query::<&Player>().iter(world).count(),
        0,
        "a player left over"
    );
    h.frames(2);
    assert_eq!(h.menu_state(), MenuState::Solo);

    // opened again at once, the world waits on its card for the cancelled world's server, and
    // Cancel still goes back to the list
    let closing = L::lang(CLOSING_LAST_WORLD).within(L::marker::<ConnectingCard>());
    h.play_world("Survie");
    h.wait_for(&closing, SCREEN);
    h.frames(3);
    assert_eq!(h.game_state(), GameState::PreGameLoading);
    h.click(&L::role_lang(Role::Button, "common.cancel"));
    h.wait_for_game_state(GameState::Menu, SCREEN);
    h.frames(2);
    assert_eq!(h.menu_state(), MenuState::Solo);

    // once that server stopped, the world starts
    h.play_world("Survie");
    h.wait_for(&closing, SCREEN);
    release.send(()).unwrap();
    h.wait_for_game_state(GameState::Game, SERVER);
    let center = player_chunk(&mut h);
    let blocks = &h.world().resource::<ClientWorldMap>().blocks;
    assert_eq!(chunks_around(blocks, center, 1), (27, 27));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_server_that_never_answers_times_out_then_says_it_runs_another_version() {
    let mut h = Harness::start(nowhere(), Options::default());
    h.world_mut()
        .insert_resource(ConnectTimeout(CONNECT_TIMEOUT));
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    // offline, as an old server without a status port reads: it may still be joined
    h.wait_for(
        &L::lang("servers.status.offline").within(L::role(Role::ListItem, "Nowhere")),
        SERVER,
    );
    let join = h.get(&L::role_lang(Role::Button, "servers.join"));
    assert!(h.world().get::<InteractionDisabled>(join).is_none());

    let t0 = Instant::now();
    h.join_server_card("Nowhere");
    h.wait_for(&card_title("Joining \"Nowhere\""), SCREEN);
    let card = h.rect_of(&L::marker::<ConnectingCard>());
    let no_answer = error_card("Cannot reach \"Nowhere\"");
    h.wait_for(&no_answer, SERVER);
    assert!(t0.elapsed() >= CONNECT_TIMEOUT, "{:?}", t0.elapsed());
    // the error card takes the place of the connecting card: the same width, the same centre
    h.frames(1);
    let panel =
        h.rect_of(&L::marker::<DialogPanel>().within(error_card("Cannot reach \"Nowhere\"")));
    assert_eq!(panel.width(), card.width());
    assert!(
        panel.center().distance(card.center()) < 1.0,
        "the error card at {panel:?}, the connecting card at {card:?}"
    );
    assert!(h.is_visible(&L::text_containing("127.0.0.1:9").within(no_answer)));
    assert_eq!(h.focus_label().as_deref(), Some(crate::i18n::tr(TRY_AGAIN)));
    assert_eq!(h.menu_state(), MenuState::ConnectError);
    assert_eq!(h.game_state(), GameState::Menu);

    // the server answers its status now, in another version; the real timeout was waited once
    h.world_mut()
        .insert_resource(StatusProbe(|_| ServerStatus::Incompatible));
    h.world_mut()
        .insert_resource(ConnectTimeout(Duration::from_millis(500)));
    h.press(KeyCode::Enter);
    h.wait_for(&card_title("Joining \"Nowhere\""), SCREEN);
    let incompatible = error_card("\"Nowhere\" runs another version");
    h.wait_for(&incompatible, SERVER);
    // trying again cannot help: only the way back is offered
    h.frames(1);
    assert!(!h.is_visible(&L::lang(TRY_AGAIN).within(incompatible)));
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("connect.back_servers"))
    );

    h.press(KeyCode::Escape);
    h.wait_for_game_state(GameState::Menu, SCREEN);
    h.wait_until("the server list", SCREEN, |w| {
        *w.resource::<State<MenuState>>().get() == MenuState::Multi
    });
    h.frames(2);
    assert_eq!(h.menu_state(), MenuState::Multi);
    assert_eq!(selected_server(&mut h).as_deref(), Some("Nowhere"));
    assert_eq!(h.focus_label().as_deref(), Some("Nowhere"));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn an_invalid_player_name_is_said_before_connecting() {
    let options = Options {
        player_name: Some("".into()),
        ..default()
    };
    let mut h = Harness::start(nowhere(), options);
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Nowhere");
    let invalid_name = error_card("Your name is not accepted");
    h.wait_for(&invalid_name, SCREEN);
    // no packet left: no connection was opened
    assert_no_connection(h.world());
    // trying again cannot help: only the way back is offered
    h.frames(1);
    assert!(!h.is_visible(&L::lang(TRY_AGAIN).within(invalid_name)));
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("connect.back_servers"))
    );

    h.hover_at(Vec2::ZERO);
    h.assert_screenshot("connect_error");

    h.click(&L::role_lang(Role::Button, "connect.back_servers"));
    h.wait_until("the server list", SCREEN, |w| {
        *w.resource::<State<MenuState>>().get() == MenuState::Multi
    });
    h.frames(2);
    assert_eq!(h.menu_state(), MenuState::Multi);
    assert_eq!(selected_server(&mut h).as_deref(), Some("Nowhere"));

    // the session that ended took its connection away: the next one says the same without one
    assert!(!h.world().contains_resource::<RenetClient>());
    assert_no_connection(h.world());
    h.join_server_card("Nowhere");
    h.wait_for(&error_card("Your name is not accepted"), SCREEN);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_world_that_cannot_load_says_why_and_returns_to_its_card() {
    let folder = GameFolder::new()
        .with_world("Alpha")
        .with_broken_world("Broken");
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.click(&L::lang("home.singleplayer"));
    h.play_world("Broken");
    let title = &crate::i18n::trf("connect.cannot_open", &[("name", &"Broken")]);
    h.wait_for(&error_card(title), SERVER);
    assert!(h.is_visible(&L::lang("connect.load_failed").within(error_card(title))));
    // opening the world again would stop the same way: only the way back is offered
    h.frames(1);
    assert!(!h.is_visible(&L::lang(TRY_AGAIN).within(error_card(title))));
    assert_eq!(
        h.focus_label().as_deref(),
        Some(crate::i18n::tr("connect.back_worlds"))
    );

    h.press(KeyCode::Escape);
    h.wait_until("the world list", SCREEN, |w| {
        *w.resource::<State<MenuState>>().get() == MenuState::Solo
    });
    h.frames(2);
    assert_eq!(selected_world(&mut h).as_deref(), Some("Broken"));

    // the server that stopped was waited for: the world is not said to be still closing
    h.play_world("Broken");
    h.wait_for(&error_card(title), SERVER);
    assert!(h.is_visible(&L::lang("connect.load_failed").within(error_card(title))));
    assert!(!h.is_visible(&L::lang("connect.still_closing")));

    // the world is deleted while its card shows: the list focuses another one
    fs::remove_dir_all(h.folder().join(SAVE_PATH).join("Broken")).unwrap();
    h.press(KeyCode::Enter);
    h.wait_until("the world list", SCREEN, |w| {
        *w.resource::<State<MenuState>>().get() == MenuState::Solo
    });
    h.frames(2);
    assert_eq!(selected_world(&mut h).as_deref(), Some("Alpha"));
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_long_error_stays_inside_its_card_at_800x600() {
    let name = "W".repeat(32);
    let options = Options {
        width: 800,
        height: 600,
        ..default()
    };
    let mut h = Harness::start(GameFolder::new().with_broken_world(&name), options);
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.click(&L::lang("home.singleplayer"));
    h.play_world(&name);
    let title = crate::i18n::trf("connect.cannot_open", &[("name", &name)]);
    h.wait_for(&error_card(&title), SERVER);
    h.frames(1);
    let panel = L::marker::<DialogPanel>().within(error_card(&title));
    let panel_rect = h.rect_of(&panel);
    let panel = h.get(&panel);
    let room = h
        .world()
        .get::<ComputedNode>(panel)
        .unwrap()
        .content_box()
        .width();
    for text in [
        L::text(&title).within(error_card(&title)),
        L::lang("connect.load_failed").within(error_card(&title)),
    ] {
        let rect = h.rect_of(&text);
        assert!(
            panel_rect.contains(rect.min) && panel_rect.contains(rect.max),
            "{text:?} at {rect:?} leaves the card at {panel_rect:?}"
        );
        // the glyphs, not the node, which the dialog keeps inside itself whatever its text
        let entity = h.get(&text);
        let glyphs = h.world().get::<TextLayoutInfo>(entity).unwrap().size.x;
        assert!(
            glyphs <= room,
            "{text:?} is {glyphs} px wide in a card of {room} px"
        );
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_refused_join_says_why_and_a_stopped_server_sends_the_player_back_to_its_card() {
    let (addr, server) = spawn_test_server("dedicated");

    // another player already plays as `Tester`, the name of the player
    let intruder = RawClient::join(addr, 77, Some("Tester"));
    intruder.wait_ready(SERVER);
    let ip = format!("127.0.0.1:{}", addr.port());
    let folder = GameFolder::new()
        .with_servers(&[("Local test", &ip)])
        .with_world("Survie");
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.wait_for(
        &L::text("1 / 64").within(L::role(Role::ListItem, "Local test")),
        SERVER,
    );

    h.join_server_card("Local test");
    let refused = &crate::i18n::trf("connect.refused", &[("name", &"Local test")]);
    h.wait_for(&error_card(refused), SERVER);
    assert!(h.is_visible(&L::text_containing("\"Tester\"").within(error_card(refused))));
    assert_eq!(h.focus_label().as_deref(), Some(crate::i18n::tr(TRY_AGAIN)));

    // the name is free once the server no longer counts the other player
    intruder.leave();
    let start = Instant::now();
    while !matches!(query_status(&ip), ServerStatus::Online { players: 0, .. }) {
        assert!(
            start.elapsed() < scaled(SERVER),
            "the server still counts the other player"
        );
    }
    h.press(KeyCode::Enter);
    h.wait_for(&card_title("Joining \"Local test\""), SCREEN);
    h.wait_for_game_state(GameState::Game, SERVER);

    RawClient::join(addr, 78, None).exit();
    h.wait_for(&error_card("\"Local test\" stopped"), SERVER);
    assert_eq!(h.game_state(), GameState::Menu);

    h.press(KeyCode::Escape);
    h.wait_until("the server list", SCREEN, |w| {
        *w.resource::<State<MenuState>>().get() == MenuState::Multi
    });
    h.frames(2);
    assert_eq!(selected_server(&mut h).as_deref(), Some("Local test"));
    // the session is torn down: nothing of it is left for the next one
    let world = h.world();
    assert!(!world.contains_resource::<RenetClient>());
    assert_no_connection(world);
    assert!(!world.contains_resource::<SessionEnd>());
    assert_eq!(
        world.resource::<TargetServer>().state,
        TargetServerState::Initial
    );
    let map = world.resource::<ClientWorldMap>();
    assert_eq!(map.blocks.chunk_positions().count(), 0);
    assert!(map.render.is_empty());
    // its folder is deleted once the server saved and stopped
    assert_eq!(server.join().unwrap(), Ok(()));

    // and the next session opens
    h.press(KeyCode::Escape);
    h.wait_for(&L::lang("home.singleplayer"), SCREEN);
    h.click(&L::lang("home.singleplayer"));
    h.play_world("Survie");
    h.wait_for_game_state(GameState::Game, SERVER);
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_player_off_the_whitelist_or_kicked_is_told_why_on_the_error_card() {
    let addr = spawn_dedicated_server(
        "dedicated",
        &[
            (server::OPS_FILE, r#"["Admin"]"#),
            (server::WHITELIST_FILE, "(enabled: true, players: [])"),
        ],
    );
    // an operator joins whatever the whitelist says
    let admin = RawClient::join(addr, 77, Some("admin"));
    admin.wait_ready(SERVER);
    let ip = format!("127.0.0.1:{}", addr.port());
    let folder = GameFolder::new().with_servers(&[("Local test", &ip)]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Local test");

    let dismissed = &crate::i18n::trf("connect.dismissed", &[("name", &"Local test")]);
    h.wait_for(&error_card(dismissed), SERVER);
    assert!(h.is_visible(&L::lang("server.not_whitelisted").within(error_card(dismissed))));
    assert_eq!(h.game_state(), GameState::Menu);
    assert_eq!(h.focus_label().as_deref(), Some(crate::i18n::tr(TRY_AGAIN)));

    assert_eq!(
        admin.run_command("/whitelist add Tester", SERVER),
        "Added Tester to the whitelist"
    );
    h.press(KeyCode::Enter);
    h.wait_for_game_state(GameState::Game, SERVER);

    assert_eq!(
        admin.run_command("/kick tester see you", SERVER),
        "Kicked tester"
    );
    h.wait_for(&error_card(dismissed), SERVER);
    assert!(h.is_visible(
        &L::text(&crate::i18n::trf(
            "server.kicked_reason",
            &[("reason", &"see you")]
        ))
        .within(error_card(dismissed))
    ));
    assert_eq!(h.game_state(), GameState::Menu);
    admin.leave();
}

/// The server tells the boss near a player while its world loads: a loading cancelled then must
/// not leave its bar to the next world.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_session_forgets_what_the_last_was_told_while_it_loaded() {
    use crate::ui::credits::CreditsDue;
    use crate::ui::hud::boss::NearBoss;
    use shared::messages::BossBar;
    use shared::world::MobKind;

    let mut h = Harness::start(nowhere(), Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.world_mut().resource_mut::<NearBoss>().0 = Some(BossBar {
        kind: MobKind::EmberMother,
        health: 100,
        max_health: 200,
        size: None,
    });
    h.world_mut().resource_mut::<CreditsDue>().0 = true;
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Nowhere");
    h.wait_for_game_state(GameState::PreGameLoading, SCREEN);
    assert_eq!(*h.world().resource::<NearBoss>(), NearBoss(None));
    assert!(!h.world().resource::<CreditsDue>().0);
}
