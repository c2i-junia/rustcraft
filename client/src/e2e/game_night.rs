//! The standings of a Game Night, in the lobby (`data/network/lobby/`, built by `just build-mods
//! lobby`) off the network: the night a hub would send is given to the client as its server
//! would, and its standings show in the middle of the screen with the vote; a click on an option
//! sends `/night vote <n>` to the server, which, off the network, answers that the night is the
//! official server's. Then its podium, with the crown of the winner, also in the group's panel.

use shared::messages::{
    GameNightOption, GameNightRow, GameNightStage, GameNightView, PartyPanelMember,
    PartyPanelPlace, PartyPanelView,
};

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::locator::Locator as L;
use super::seed::GameFolder;
use super::waiting_room::spawn_pack_server;
use crate::state::GameState;
use crate::ui::hud::party::PartyPanel;
use crate::ui::menus::game_night::GameNight;

fn night(stage: GameNightStage, winner: Option<&str>) -> GameNightView {
    let row = |name: &str, points, gained, color, you| GameNightRow {
        name: name.to_string(),
        points,
        gained,
        color,
        you,
    };
    let option = |game: &str, votes| GameNightOption {
        game: game.to_string(),
        votes,
    };
    GameNightView {
        stage,
        game: 2,
        games: 5,
        multiplier: 150,
        rows: vec![
            row("Blair", 200, 100, 0x5FE1FF, false),
            row("Tester", 150, 50, 0xFF6A1A, true),
        ],
        options: vec![
            option("replica.name", 0),
            option("wall.name", 1),
            option("floor.name", 0),
        ],
        vote: None,
        ready: false,
        players: 2,
        seconds: 21,
        finale: String::new(),
        finalists: Vec::new(),
        winner: winner.map(str::to_string),
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_standings_of_a_game_night_show_its_vote_then_its_podium() {
    let addr = spawn_pack_server("lobby");
    let folder =
        GameFolder::new().with_servers(&[("Lobby", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Lobby");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_for(&L::text("Games (/play <game>):"), SERVER);

    // The vote after the second game
    h.world_mut()
        .insert_resource(PartyPanel(Some(PartyPanelView {
            members: vec![
                PartyPanelMember {
                    name: "Tester".to_string(),
                    leader: true,
                    you: true,
                    place: PartyPanelPlace::Lobby,
                    crown: false,
                    level: 1,
                },
                PartyPanelMember {
                    name: "Blair".to_string(),
                    leader: false,
                    you: false,
                    place: PartyPanelPlace::Lobby,
                    crown: false,
                    level: 1,
                },
            ],
            invited_by: Vec::new(),
        })));
    h.world_mut()
        .insert_resource(GameNight(Some(night(GameNightStage::Vote, None))));
    h.wait_for(&L::text("Game Night · after game 2 of 5"), SERVER);
    assert!(h.is_visible(&L::text("Vote for game 3, worth ×1.5")));
    assert!(h.is_visible(&L::text(&crate::i18n::trf(
        "game_night.panel.next_in",
        &[("seconds", &21)]
    ))));
    h.snapshot("game_night_vote");
    // a click votes: the server, off the network, has no night, and says so in the chat once
    // the standings close
    h.click(&L::text("[1] Replica (0)"));
    h.frames(10);
    h.world_mut().insert_resource(GameNight(None));
    h.wait_for(
        &L::text_containing("/night is only available on the official server"),
        SERVER,
    );

    h.snapshot("game_night_chat");

    // The podium: the winner wears the crown, there and in the group
    let mut crowned = h.world_mut().resource::<PartyPanel>().0.clone().unwrap();
    crowned.members[1].crown = true;
    h.world_mut().insert_resource(PartyPanel(Some(crowned)));
    let mut podium = night(GameNightStage::Podium, Some("Blair"));
    podium.options.clear();
    podium.seconds = 30;
    h.world_mut().insert_resource(GameNight(Some(podium)));
    h.wait_for(&L::text("Game Night · the podium"), SERVER);
    assert!(h.is_visible(&L::text(
        "Blair wins the night and wears its crown for a week!"
    )));
    h.snapshot("game_night_podium");

    // The night over: the standings go
    h.world_mut().insert_resource(GameNight(None));
    h.wait_until("the standings gone", SERVER, |w| {
        w.resource::<GameNight>().0.is_none()
    });
    h.frames(2);
    assert!(!h.is_visible(&L::text("Game Night · the podium")));
}
