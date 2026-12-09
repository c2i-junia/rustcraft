//! The waiting room of a mini-game of the official network, on a server running Collapse
//! (`data/network/floor/`, built by `just build-mods floor`) off the network: the panel shows in
//! place of the side panel, the key G and a click on Ready (the chat open, which stays open with
//! its text) say the player is ready, a click on an option of the rules or its key (Y for the
//! first) changes it for both and takes the votes back, and once the other player is ready too,
//! the round starts and the panel goes.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};

use bevy::input::keyboard::KeyCode;
use shared::world::{WorldGenSettings, WorldPreset};
use shared::{GameFolderPaths, GameServerConfig, NewWorldSettings};

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use bevy::prelude::*;
use bevy::text::EditableText;

use crate::state::GameState;
use crate::ui::hud::chat::{ChatInput, ChatRoot};
use crate::ui::hud::waiting_room::WaitingRoom;

/// A server of Collapse in a void world, writing nothing, as the hub starts one, with its clock,
/// which the test may hold.
pub(super) fn spawn_floor_server_with_clock() -> (SocketAddr, server::ServerClock) {
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/floor");
    let clock = server::ServerClock::default();
    (spawn("floor", pack, &[], clock.clone()), clock)
}

/// A server of the network pack `name` (`data/network/<name>/`) in a void world, writing
/// nothing, as the hub starts one, but off the network.
pub(super) fn spawn_pack_server(name: &str) -> SocketAddr {
    spawn_pack_server_with_ops(name, &[])
}

/// The same, the players named `ops` its operators.
pub(super) fn spawn_pack_server_with_ops(name: &str, ops: &[&str]) -> SocketAddr {
    let pack = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../data/network")
        .join(name);
    spawn_pack_server_at(name, pack, ops)
}

/// `spawn_pack_server_with_ops` of the network pack `name` in the folder `pack`, such as a pack
/// of the server's tests.
pub(super) fn spawn_pack_server_at(name: &str, pack: PathBuf, ops: &[&str]) -> SocketAddr {
    spawn(name, pack, ops, server::ServerClock::default())
}

fn spawn(name: &str, pack: PathBuf, ops: &[&str], clock: server::ServerClock) -> SocketAddr {
    server::mods::testing::assert_built(&pack);
    let folder = GameFolder::new();
    if !ops.is_empty() {
        let ops: Vec<server::Entry> = ops.iter().map(|&name| server::Entry::named(name)).collect();
        server::Permissions::add_operators(folder.path(), &ops).expect("the operators");
    }
    let (socket, status) = server::acquire_local_socket_pair(IpAddr::V4(Ipv4Addr::LOCALHOST))
        .expect("the sockets of the server");
    let addr = socket.local_addr().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: folder.path().to_path_buf(),
        assets_folder_path: folder.path().join("assets"),
    };
    let config = GameServerConfig {
        world_name: name.to_string(),
        is_solo: false,
        solo_host: None,
        saves: None,
        max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
        max_players: shared::MAX_PLAYERS,
        new_world: NewWorldSettings {
            generation: Some(WorldGenSettings {
                preset: WorldPreset::Void,
                villages: false,
                dungeons: false,
                ..Default::default()
            }),
            ..Default::default()
        },
        auth: Default::default(),
        content: Default::default(),
        mods: Default::default(),
    };
    let options = server::ServerOptions {
        network_packs: vec![(name.to_string(), pack)],
        ephemeral: true,
        telemetry: false,
        clock,
        bench: false,
        spawn_at_rim: None,
        park: None,
        habitants: false,
    };
    std::thread::spawn(move || {
        let _folder = folder;
        server::init_with_options(socket, Some(status), config, paths, None, options)
    });
    addr
}

/// Lets the held `clock` of the server through one tick at a time, a frame of the client after
/// each, until `condition` holds on the client: what the client is to be seen doing then is not
/// over on the server before the client gets to it, however slow it is. The clock of the client
/// all but stands meanwhile (1 ms a frame): its frames come faster than the ticks, and a shot it
/// plays would end before the server sends the next one.
#[track_caller]
pub(super) fn step_until(
    h: &mut Harness,
    clock: &server::ServerClock,
    what: &str,
    condition: impl Fn(&bevy::prelude::World) -> bool,
) {
    use bevy::time::TimeUpdateStrategy;
    use std::time::{Duration, Instant};

    let before = std::mem::replace(
        &mut *h.world_mut().resource_mut::<TimeUpdateStrategy>(),
        TimeUpdateStrategy::ManualDuration(Duration::from_millis(1)),
    );
    let timeout = super::harness::scaled(SERVER);
    let start = Instant::now();
    while !condition(h.world()) {
        clock.step();
        while !clock.stepped() {
            assert!(
                start.elapsed() < timeout,
                "timed out after {timeout:?} stepping the server to {what}"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        h.frames(1);
        assert!(
            start.elapsed() < timeout,
            "timed out after {timeout:?} stepping the server to {what}"
        );
    }
    h.world_mut().insert_resource(before);
}

/// The player of `h`, in a waiting room, sets the option Bots to none (`/option bots off`), as it
/// fills the round by default, and waits for the room to have no bot: the test plays with its
/// players only.
pub(super) fn no_bots(h: &mut Harness) {
    h.command("/option bots off");
    h.wait_until("a room without bots", SERVER, |w| {
        w.resource::<WaitingRoom>().0.as_ref().is_some_and(|room| {
            let none = room
                .options
                .iter()
                .any(|option| option.id == "bots" && option.value == "minigame.option.bots.off");
            none && room.players.iter().all(|p| !p.name.starts_with("Bot "))
        })
    });
}

fn room(h: &Harness) -> Option<shared::messages::WaitingRoomView> {
    h.world().resource::<WaitingRoom>().0.clone()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_waiting_room_shows_and_the_votes_of_both_players_start_the_round() {
    let (addr, clock) = spawn_floor_server_with_clock();
    let folder =
        GameFolder::new().with_servers(&[("Floor", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Floor");
    h.wait_for_game_state(GameState::Game, SERVER);
    no_bots(&mut h);

    // Alone, short of the 2 players of Collapse, no countdown runs: a slow machine has all the
    // time it needs to say ready, where the 20 s of two players once started the round
    h.wait_for(&L::lang("waiting_room.ready"), SERVER);
    assert!(h.is_visible(&L::text("Collapse")));
    h.wait_for(
        &L::text(&crate::i18n::trf(
            "waiting_room.count",
            &[("ready", &0), ("players", &1)],
        )),
        SERVER,
    );
    assert!(h.is_visible(&L::lang("waiting_room.lobby")));

    // The key says ready, and again takes it back
    h.press(KeyCode::KeyG);
    h.wait_for(&L::lang("waiting_room.unready"), SERVER);
    assert!(h.is_visible(&L::text(&crate::i18n::trf(
        "waiting_room.count",
        &[("ready", &1), ("players", &1)]
    ))));
    h.press(KeyCode::KeyG);
    h.wait_for(&L::lang("waiting_room.ready"), SERVER);

    // The mouse, the chat open: ready again, the chat still open with what was typed. Its
    // letters are typed, not keys: g says nothing ready
    h.press(KeyCode::KeyT);
    h.wait_for(&L::marker::<ChatRoot>(), SERVER);
    h.type_text("gl hf");
    h.click(&L::lang("waiting_room.ready"));
    h.wait_for(&L::lang("waiting_room.unready"), SERVER);
    assert!(room(&h).is_some_and(|room| room.ready));
    assert!(
        h.is_visible(&L::marker::<ChatRoot>()),
        "the click closed the chat"
    );
    let typed = {
        let world = h.world_mut();
        let mut fields = world.query_filtered::<&EditableText, With<ChatInput>>();
        fields.single(world).unwrap().value().to_string()
    };
    assert_eq!(typed, "gl hf");
    h.press(KeyCode::Escape);

    // The rules: Match, which every game has, and Collapse's Hazards. A click gives Match its
    // next value, and takes back the vote, the rules having changed under it. Still alone: with
    // two players, the 20 s countdown of Collapse runs, which a slow machine once spent on these
    // clicks, the round starting by itself
    for text in [
        "Rules",
        "Match",
        "[Y] Single game",
        "Hazards",
        "[U] One of each",
    ] {
        assert!(h.is_visible(&L::text(text)), "{text}");
    }
    // While the player plays, the cursor is locked and the UI is not picked: a click needs the
    // cursor free, as the chat leaves it
    h.press(KeyCode::KeyT);
    h.wait_for(&L::marker::<ChatRoot>(), SERVER);
    h.click(&L::lang("minigame.option.match.single"));
    h.wait_for(&L::lang("minigame.option.match.bo3"), SERVER);
    h.wait_for(
        &L::text(&crate::i18n::trf(
            "waiting_room.count",
            &[("ready", &0), ("players", &1)],
        )),
        SERVER,
    );
    assert!(room(&h).is_some_and(|room| !room.ready));
    h.press(KeyCode::Escape);
    // the key of the first option gives it its next value too, and back
    h.press(KeyCode::KeyY);
    h.wait_for(&L::lang("minigame.option.match.bo5"), SERVER);
    h.press(KeyCode::KeyY);
    h.wait_for(&L::lang("minigame.option.match.single"), SERVER);
    h.press(KeyCode::KeyT);
    h.wait_for(&L::marker::<ChatRoot>(), SERVER);
    h.click(&L::lang("minigame.option.match.single"));
    h.wait_for(&L::lang("minigame.option.match.bo3"), SERVER);
    h.click(&L::lang("waiting_room.ready"));
    h.wait_for(&L::lang("waiting_room.unready"), SERVER);
    h.press(KeyCode::Escape);

    // A second player: the room, still in place of the panel, has both, the first still ready,
    // and the rules as they were changed
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    h.wait_until("the friend in the room", SERVER, |w| {
        w.resource::<WaitingRoom>()
            .0
            .as_ref()
            .is_some_and(|room| room.players.len() == 2)
    });
    h.wait_for(
        &L::text(&crate::i18n::trf(
            "waiting_room.count",
            &[("ready", &1), ("players", &2)],
        )),
        SERVER,
    );
    assert!(h.is_visible(&L::lang("waiting_room.unready")));
    assert!(h.is_visible(&L::lang("minigame.option.match.bo3")));
    assert!(
        !h.is_visible(&L::text("Players: 2/12")),
        "the side panel gives way to the room"
    );
    h.snapshot("waiting_room");

    // The friend is ready too: the round starts 3 s later, and the room goes. Those 3 s are of the
    // clock of the server, held so that a slow client sees them
    friend.run_command("/start", SERVER);
    clock.hold();
    step_until(&mut h, &clock, "the vote's countdown", |w| {
        w.resource::<WaitingRoom>()
            .0
            .as_ref()
            .is_some_and(|room| room.countdown.is_some_and(|left| left <= 3))
    });
    step_until(&mut h, &clock, "the round", |w| {
        w.resource::<WaitingRoom>().0.is_none()
    });
    assert!(!h.is_visible(&L::lang("waiting_room.unready")));
    clock.release();
    friend.leave();
}
