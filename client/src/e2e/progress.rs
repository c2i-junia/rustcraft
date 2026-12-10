//! The achievements: the toast of one just earned, and their tab of the Journal, opened from the
//! pause menu, with the statistics; and the statistics in the credits.

use web_time::Instant;

use accesskit::Role;
use bevy::prelude::*;
use shared::messages::ClientToServerMessage;
use shared::players::progress::{Achievement, FirstStep};
use shared::world::{ItemId, ItemStack};

use super::game::enter_world_with;
use super::harness::{Options, SCREEN, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::network::pump::NetworkPump;
use crate::network::SendGameMessageExtension;
use crate::ui::credits::CreditsDue;
use crate::ui::hud::debug::HudRoot;
use crate::ui::hud::effects::EffectsColumn;
use crate::ui::hud::first_steps::FirstStepHint;
use crate::ui::hud::progress::PlayerProgress;
use crate::ui::menus::journal::{JournalTab, JournalTabs};
use crate::ui::menus::pause::PauseMenu;
use crate::ui::menus::progress::ProgressRoot;

const SIZES: [(u32, u32); 2] = [(1280, 720), (800, 600)];

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn an_achievement_earned_is_told_then_listed_with_the_others() {
    let folder = GameFolder::new()
        .with_world("Feats")
        .with_player("Feats", "Tester", |player| {
            player.progress.stats.play_ticks = 20 * 60 * 125;
            player.progress.stats.blocks_mined = 321;
            player.progress.achievements = vec![Achievement::Tool, Achievement::Night];
            let item_id = ItemId::IronIngot;
            let item_type = item_id.get_default_type();
            let nb = 1;
            let stack = ItemStack {
                item_id,
                item_type,
                nb,
            };
            player.inventory.inner.insert(0, stack);
        });
    let mut h = enter_world_with(folder, "Feats", Options::default());
    h.wait_for(&L::text("Achievement: Worth the Climb Down"), SERVER);
    for (width, height) in SIZES {
        h.resize(width, height);
        h.snapshot("toast");
    }
    h.wait_until("the progress", SERVER, |w| {
        let progress = w.resource::<PlayerProgress>().0.as_ref();
        progress.is_some_and(|progress| progress.achievements.len() == 3)
    });
    h.resize(1280, 720);
    h.press(KeyCode::Escape);
    h.wait_for(&L::marker::<PauseMenu>(), SCREEN);
    for (width, height) in SIZES {
        h.resize(width, height);
        h.snapshot("pause");
    }
    let journal = L::role_lang(Role::Button, "journal.title");
    h.click(&journal);
    h.click(
        &L::role_lang(Role::Tab, JournalTab::Progress.key()).within(L::marker::<JournalTabs>()),
    );
    h.wait_for(&L::marker::<ProgressRoot>(), SCREEN);
    let earned = format!("3 of {} earned", Achievement::ALL.len());
    h.wait_for(&L::text(&earned), SCREEN);
    h.assert_focus_rings();
    for (width, height) in SIZES {
        h.resize(width, height);
        h.snapshot("achievements");
    }
    h.click(&L::role(Role::Tab, "Statistics"));
    h.wait_for(&L::text("2 h 05 min"), SCREEN);
    assert!(h.is_visible(&L::text("321")));
    for (width, height) in SIZES {
        h.resize(width, height);
        h.snapshot("statistics");
    }
    h.press(KeyCode::Escape);
    assert!(h.find(&L::marker::<ProgressRoot>()).is_empty());
    assert!(h.is_visible(&journal), "back to the pause menu");

    h.world_mut().resource_mut::<CreditsDue>().0 = true;
    h.wait_for(&L::text("Blocks mined: 321"), SCREEN);
    let start = Instant::now();
    while start.elapsed().as_secs() < 7 {
        h.frames(5);
    }
    h.snapshot("credits");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_new_player_is_shown_the_first_steps_one_after_the_other() {
    let folder = GameFolder::new()
        .with_file("interface.ron", "()")
        .with_world("Steps");
    let mut h = enter_world_with(folder, "Steps", Options::default());
    h.set_time("day");
    h.wait_for(&L::text("W").within(L::marker::<FirstStepHint>()), SERVER);
    let start = Instant::now();
    while start.elapsed().as_secs_f32() < 1.5 {
        h.frames(1);
    }
    for (width, height) in SIZES {
        h.resize(width, height);
        h.snapshot("move");
    }
    for step in [FirstStep::Move, FirstStep::Wood, FirstStep::Inventory] {
        // between two frames, the connection is lent to the pump
        h.world().resource::<NetworkPump>().with_lent(|client| {
            let client = client.expect("connected");
            client.send_game_message(ClientToServerMessage::FirstStep(step));
        });
    }
    let text = L::text("Make planks of the wood, then a crafting table of four planks");
    h.wait_for(&text, SERVER);
    let start = Instant::now();
    while start.elapsed().as_secs_f32() < 1.5 {
        h.frames(1);
    }
    for (width, height) in SIZES {
        h.resize(width, height);
        h.snapshot("crafting_table");
    }
    let steps = vec![FirstStep::Move, FirstStep::Wood, FirstStep::Inventory];
    h.wait_until("the steps kept", SERVER, |w| {
        let progress = w.resource::<PlayerProgress>().0.as_ref();
        progress.is_some_and(|progress| progress.steps == steps)
    });
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_debug_overlay_the_effects_and_the_first_step_hint_never_overlap() {
    let folder = GameFolder::new()
        .with_file("interface.ron", "()")
        .with_world("Corner");
    let mut h = enter_world_with(folder, "Corner", Options::default());
    let hint = L::marker::<FirstStepHint>();
    h.wait_for(&L::text("W").within(L::marker::<FirstStepHint>()), SERVER);
    // A row as tall as an effect, in place of one the server would give
    let column = h
        .world_mut()
        .query_filtered::<Entity, With<EffectsColumn>>()
        .single(h.world())
        .unwrap();
    h.world_mut().spawn((
        Node {
            width: px(36.),
            height: px(36.),
            ..default()
        },
        ChildOf(column),
    ));
    h.frames(2);
    let hidden = h.rect_of(&hint);

    h.press(KeyCode::F3);
    h.frames(2);
    let overlay = h.rect_of(&L::marker::<HudRoot>());
    let effects = h.rect_of(&L::marker::<EffectsColumn>());
    let shown = h.rect_of(&hint);
    assert!(
        overlay.max.y <= effects.min.y,
        "{overlay:?} over {effects:?}"
    );
    assert!(effects.max.y <= shown.min.y, "{effects:?} over {shown:?}");
    assert!(overlay.max.y <= shown.min.y, "{overlay:?} over {shown:?}");

    // Hidden again, the overlay leaves no gap above the effects and the hint
    h.press(KeyCode::F3);
    h.frames(2);
    assert_eq!(h.rect_of(&hint), hidden);
}
