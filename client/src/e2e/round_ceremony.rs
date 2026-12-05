//! The ceremony of a round of a mini-game of the official network, on a server running Collapse
//! (`data/network/floor/`, built by `just build-mods floor`) off the network: the intro
//! card and its countdown, the bar at the top while the round runs, then the results with the
//! cursor free, and Play again, which keeps the player in the instance, ready for the next round.

use bevy::input::keyboard::KeyCode;

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::waiting_room::{spawn_floor_server_with_clock, step_until};
use crate::state::GameState;
use crate::ui::hud::round_hud::RoundHud;
use crate::ui::hud::round_intro::RoundIntro;
use crate::ui::hud::waiting_room::WaitingRoom;
use crate::ui::hud::UIMode;
use crate::ui::menus::round_results::RoundResults;

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_round_opens_with_its_card_ends_with_its_results_and_plays_again() {
    let (addr, clock) = spawn_floor_server_with_clock();
    let folder =
        GameFolder::new().with_servers(&[("Floor", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Floor");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));

    // Both players ready: the intro card shows, its countdown beats
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    h.press(KeyCode::KeyG);
    h.wait_for(&L::text("[G] Not ready"), SERVER);
    friend.run_command("/start", SERVER);
    // The card, its countdown and the results last seconds of the clock of the server, which a
    // client drawing slowly on a loaded machine falls behind: held from here, the clock is let
    // through a tick at a time until the client shows what is looked at
    clock.hold();
    step_until(&mut h, &clock, "the intro card", |w| {
        w.resource::<RoundIntro>().0.is_some()
    });
    h.wait_for(&L::text("COLLAPSE"), SERVER);
    assert!(h.is_visible(&L::text(
        "Stay up: a point a second, 30 to the last one standing"
    )));
    step_until(&mut h, &clock, "the countdown", |w| {
        w.resource::<RoundIntro>()
            .0
            .as_ref()
            .is_some_and(|intro| intro.countdown.is_some_and(|beat| beat > 0))
    });
    h.snapshot("round_intro");

    // The round runs: the card goes, the bar shows both players
    step_until(&mut h, &clock, "the bar", |w| {
        w.resource::<RoundHud>()
            .0
            .as_ref()
            .is_some_and(|hud| hud.entries.len() == 2)
    });
    step_until(&mut h, &clock, "the card gone", |w| {
        w.resource::<RoundIntro>().0.is_none()
    });
    h.snapshot("round_hud");

    // The friend leaves: the player wins, the results show with the cursor free
    friend.leave();
    step_until(&mut h, &clock, "the results", |w| {
        w.resource::<RoundResults>().0.is_some()
    });
    h.wait_for(&L::text("Victory! · Collapse"), SERVER);
    h.wait_for(&L::text("Play again (0/1)"), SERVER);
    assert!(h.is_visible(&L::text("[L] Back to lobby")));
    let results = h.world().resource::<RoundResults>().0.clone().unwrap();
    assert!(
        results
            .rows
            .iter()
            .all(|row| row.stat == "floor.results.points"),
        "the key of the stat whole: {results:?}"
    );
    assert!(h.world().resource::<RoundHud>().0.is_none());
    h.wait_until("the cursor free", SERVER, |w| {
        *w.resource::<UIMode>() == UIMode::Opened
    });
    h.snapshot("round_results");

    // Play again: everyone chose, the results close at once, the player waits ready
    h.click(&L::text("Play again (0/1)"));
    step_until(&mut h, &clock, "the waiting room again", |w| {
        w.resource::<RoundResults>().0.is_none()
            && w.resource::<WaitingRoom>()
                .0
                .as_ref()
                .is_some_and(|room| room.ready)
    });
    assert!(h.is_visible(&L::text("[G] Not ready")));
    step_until(&mut h, &clock, "the cursor taken back", |w| {
        *w.resource::<UIMode>() != UIMode::Opened
    });
    clock.release();
}
