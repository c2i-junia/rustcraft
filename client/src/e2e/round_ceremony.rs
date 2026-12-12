//! The ceremony of a round of a mini-game of the official network, on a server running Collapse
//! (`games/floor/`, built by `just build-mods floor`) off the network: the intro
//! card and its countdown, the bar at the top while the round runs, then the results with the
//! cursor free, and Play again, which keeps the player in the instance, ready for the next round.
//! The chat open when the results show stays open with what was typed, as it does over a click on
//! their buttons, and it opens over them.

use bevy::input::keyboard::KeyCode;
use bevy::prelude::{With, World};
use bevy::text::EditableText;

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::waiting_room::{no_bots, spawn_floor_server_with_clock, step_until};
use crate::replay::hud::{ReplayAsk, ReplayButton};
use crate::replay::{ReplaySent, Replays};
use crate::state::GameState;
use crate::ui::hud::chat::{ChatInput, ChatRoot};
use crate::ui::hud::round_hud::RoundHud;
use crate::ui::hud::round_intro::RoundIntro;
use crate::ui::hud::waiting_room::WaitingRoom;
use crate::ui::hud::UIMode;
use crate::ui::menus::round_results::{RoundResults, RoundResultsRoot};

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_round_opens_with_its_card_ends_with_its_results_and_plays_again() {
    let (addr, clock) = spawn_floor_server_with_clock();
    let folder =
        GameFolder::new().with_servers(&[("Floor", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Floor");
    h.wait_for_game_state(GameState::Game, SERVER);
    no_bots(&mut h);

    // Both players ready: the intro card shows, its countdown beats
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    h.wait_for(&L::lang("waiting_room.ready"), SERVER);
    h.press(KeyCode::KeyG);
    h.wait_for(&L::lang("waiting_room.unready"), SERVER);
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

    // The chat open, something typed: the friend leaves, the player wins, the results show and
    // take the focus, which leaves the chat open with its text
    h.press(KeyCode::KeyT);
    h.wait_for(&L::marker::<ChatRoot>(), SERVER);
    h.type_text("gg");
    friend.leave();
    step_until(&mut h, &clock, "the results", |w| {
        w.resource::<RoundResults>().0.is_some()
    });
    // the end plays again first, the results waiting for it, the chat open over it; the player
    // saw enough, and the turn about the winner comes
    step_until(&mut h, &clock, "the replay", |w| {
        w.resource::<Replays>().plays()
    });
    assert!(
        !h.is_visible(&L::marker::<RoundResultsRoot>()),
        "the results wait for the replay"
    );
    assert!(
        h.is_visible(&L::marker::<ChatRoot>()),
        "the replay closed the chat"
    );
    h.world_mut().write_message(ReplayAsk(ReplayButton::Seen));
    step_until(&mut h, &clock, "the replay over", |w| {
        w.resource::<ReplaySent>().0.is_none()
    });
    h.wait_for(&L::text("Victory! · Collapse"), SERVER);
    h.wait_for(&L::lang("minigame.again"), SERVER);
    h.frames(3);
    assert!(
        h.is_visible(&L::marker::<ChatRoot>()),
        "the results closed the chat"
    );
    assert_eq!(chat_text(h.world_mut()), "gg");
    // closed, the cursor is free over the results
    h.press(KeyCode::Escape);
    assert!(h.is_visible(&L::lang("waiting_room.lobby")));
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

    // The chat opens over the results; a click on Play again leaves it open with its text, and
    // the key of Play again is a letter typed meanwhile. Everyone chose: the results close at
    // once, the player waits ready
    h.press(KeyCode::KeyT);
    h.wait_for(&L::marker::<ChatRoot>(), SERVER);
    h.type_text("gg wp");
    h.click(&L::lang("minigame.again"));
    step_until(&mut h, &clock, "the waiting room again", |w| {
        w.resource::<RoundResults>().0.is_none()
            && w.resource::<WaitingRoom>()
                .0
                .as_ref()
                .is_some_and(|room| room.ready)
    });
    assert!(h.is_visible(&L::lang("waiting_room.unready")));
    assert!(
        h.is_visible(&L::marker::<ChatRoot>()),
        "the click closed the chat"
    );
    assert_eq!(chat_text(h.world_mut()), "gg wp");
    h.press(KeyCode::Escape);
    step_until(&mut h, &clock, "the cursor taken back", |w| {
        *w.resource::<UIMode>() != UIMode::Opened
    });
    clock.release();
}

/// What the field of the chat holds.
fn chat_text(world: &mut World) -> String {
    let mut fields = world.query_filtered::<&EditableText, With<ChatInput>>();
    fields.single(world).unwrap().value().to_string()
}
