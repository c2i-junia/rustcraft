//! The transfers between servers (`ServerToClientMessage::Transfer`): refused outside of a
//! session of the official network, followed in one, and back to the lobby once when the
//! server sent to does not answer.

use std::net::SocketAddr;
use std::time::Duration;

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

use super::connecting::spawn_dedicated_server;
use super::harness::{Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use crate::network::address::AddressResolver;
use crate::network::session::{Hop, SessionOrigin};
use crate::network::status::StatusProbe;
use crate::network::transfer::{open_network_session, TransferTimeout};
use crate::network::TargetServer;
use crate::state::GameState;
use crate::ui::menus::connecting::{ConnectingCard, TRANSFERRING};
use crate::ui::menus::MenuState;

/// A dedicated server whose operator `Admin` is online, and that operator.
fn server_with_operator(world: &str) -> (SocketAddr, RawClient) {
    let addr = spawn_dedicated_server(world, &[(server::OPS_FILE, r#"["Admin"]"#)]);
    let admin = RawClient::join(addr, 77, Some("Admin"));
    admin.wait_ready(SERVER);
    (addr, admin)
}

fn typed(addr: SocketAddr) -> String {
    format!("127.0.0.1:{}", addr.port())
}

/// The server the session is connected to, once in the game.
fn in_game_on(world: &World, addr: SocketAddr) -> bool {
    is_in(world, GameState::Game)
        && world.resource::<TargetServer>().address.map(|a| a.port()) == Some(addr.port())
}

fn hop(h: &Harness) -> Option<Hop> {
    let origin = h.world().get_resource::<SessionOrigin>()?;
    Some(origin.network()?.hop)
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_transfer_outside_of_the_official_network_is_ignored() {
    let (addr, admin) = server_with_operator("plain");
    let other = spawn_dedicated_server("elsewhere", &[]);
    let folder = GameFolder::new().with_servers(&[("Local test", &typed(addr))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Local test");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));

    let line = format!("/transfer Tester {}", typed(other));
    assert_eq!(
        admin.run_command(&line, SERVER),
        format!("Sending Tester to {}", typed(other))
    );
    // the message came and went: the player stays where it is
    h.frames(120);
    assert!(in_game_on(h.world(), addr));
    assert_eq!(hop(&h), None);
    admin.leave();
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_transfer_in_the_official_network_is_followed_and_a_failed_one_goes_back_to_the_lobby() {
    let (lobby, lobby_admin) = server_with_operator("lobby");
    let (game, game_admin) = server_with_operator("game");
    let mut h = Harness::start(GameFolder::new(), Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    // a server that does not answer is given up quickly
    h.world_mut()
        .insert_resource(TransferTimeout(Duration::from_secs(3)));

    // as the Official server button does once the hub told where the lobby is
    let lobby_address = typed(lobby);
    h.world_mut()
        .run_system_once(
            move |seams: (Res<StatusProbe>, Res<AddressResolver>),
                  mut target: ResMut<TargetServer>,
                  mut game: ResMut<NextState<GameState>>,
                  mut menu: ResMut<NextState<MenuState>>,
                  mut commands: Commands| {
                open_network_session(
                    "Official server",
                    &lobby_address,
                    (*seams.0, *seams.1),
                    &mut target,
                    &mut commands,
                    (&mut game, &mut menu),
                )
                .unwrap();
            },
        )
        .unwrap();
    h.wait_until("the lobby", SERVER, |w| in_game_on(w, lobby));
    assert_eq!(hop(&h), Some(Hop::Opened));

    // sent to the game server, the session follows
    let line = format!("/transfer Tester {}", typed(game));
    lobby_admin.run_command(&line, SERVER);
    h.wait_until("the game server", SERVER, |w| in_game_on(w, game));
    assert_eq!(hop(&h), Some(Hop::Transferred));
    assert_eq!(
        h.world().resource::<SessionOrigin>().name(),
        "Official server"
    );

    // sent where nothing answers, the session changes servers, then goes back to the lobby
    game_admin.run_command("/transfer Tester 127.0.0.1:9", SERVER);
    h.wait_for(
        &L::text(crate::i18n::tr(TRANSFERRING)).within(L::marker::<ConnectingCard>()),
        SERVER,
    );
    h.wait_until("the lobby again", SERVER, |w| in_game_on(w, lobby));
    assert_eq!(hop(&h), Some(Hop::BackToLobby));
    lobby_admin.leave();
    game_admin.leave();
}
