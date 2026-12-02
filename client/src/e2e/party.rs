//! The panel of the group of the official network, in the lobby (`data/network/lobby/`, built by
//! `just build-mods lobby`) off the network: the group a hub would send is given to the client
//! as its server would, and the panel shows at the top left, clear of the lobby's side panel at
//! the right and of the hotbar.

use shared::messages::{PartyPanelMember, PartyPanelPlace, PartyPanelView};

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::seed::GameFolder;
use super::waiting_room::spawn_pack_server;
use crate::state::GameState;
use crate::ui::hud::party::PartyPanel;

fn member(name: &str, leader: bool, you: bool, place: PartyPanelPlace) -> PartyPanelMember {
    PartyPanelMember {
        name: name.to_string(),
        leader,
        you,
        place,
        crown: false,
        level: 1,
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_group_panel_shows_at_the_top_left_of_the_lobby() {
    let addr = spawn_pack_server("lobby");
    let folder =
        GameFolder::new().with_servers(&[("Lobby", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Lobby");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));
    // the lobby's side panel, its profile unavailable off the network
    h.wait_for(&L::text("Games (/play <game>):"), SERVER);

    // Two friends, the player leading, and an invite from a third
    h.world_mut()
        .insert_resource(PartyPanel(Some(PartyPanelView {
            members: vec![
                member("Tester", true, true, PartyPanelPlace::Lobby),
                member("Blair", false, false, PartyPanelPlace::Lobby),
            ],
            invited_by: vec!["Casey".to_string()],
        })));
    h.wait_for(&L::text("Group"), SERVER);
    assert!(h.is_visible(&L::text("Blair")));
    assert!(h.is_visible(&L::text("Take a portal: the group follows")));
    assert!(h.is_visible(&L::text("Casey invites you")));
    let group = h.rect_of(&L::text("Group"));
    let sidebar = h.rect_of(&L::text("Games (/play <game>):"));
    assert!(
        group.max.x < sidebar.min.x,
        "the panel {group:?} clear of the side panel {sidebar:?}"
    );
    h.snapshot("party_panel");

    // Taken away, as in a game
    h.world_mut().insert_resource(PartyPanel(None));
    h.wait_until("the panel gone", SERVER, |w| {
        w.resource::<PartyPanel>().0.is_none()
    });
    h.frames(2);
    assert!(!h.is_visible(&L::text("Group")));
}
