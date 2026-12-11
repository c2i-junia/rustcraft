//! The thread of Claude (`ui::hud::claude`): while the server tells that Claude works, the badge
//! shows at the top right; `/claude` alone, answered by the integrated server, opens the thread
//! with the lines told so far and its Stop; Escape closes it, and a click on the badge opens it
//! again. Saved with `UI_SNAPSHOTS=1` as `claude_badge` and `claude_thread`.

use bevy::input::keyboard::KeyCode;
use shared::claude::{ClaudeNews, ThreadLine};
use shared::features::FeatureCodec;

use super::game::enter_world;
use super::harness::{SCREEN, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::network::IncomingFeatureMessage;
use crate::ui::hud::claude::{ClaudeBadge, ClaudeThreadView, StopClaude, ThreadList};

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_badge_of_a_working_claude_opens_its_thread() {
    let mut h = enter_world(GameFolder::new().with_world("Claude"), "Claude");
    let news = [
        ClaudeNews::Line(ThreadLine::Asked("build a small house here".into())),
        ClaudeNews::Working(true),
        ClaudeNews::Line(ThreadLine::Said("On it: a house of planks.".into())),
        ClaudeNews::Line(ThreadLine::Called {
            tool: "command".into(),
            detail: "/fill 2 1 2 6 4 6 oak_planks hollow".into(),
        }),
        ClaudeNews::Line(ThreadLine::Answered {
            ok: true,
            detail: "Filled 98 blocks".into(),
        }),
        ClaudeNews::Line(ThreadLine::Called {
            tool: "build".into(),
            detail: "2 cells: oak_door@south".into(),
        }),
    ];
    for news in news {
        let message = IncomingFeatureMessage(news.encode().unwrap());
        h.world_mut().write_message(message);
    }
    h.wait_for(&L::marker::<ClaudeBadge>(), SCREEN);
    h.frames(2);
    h.assert_layout_sane();
    h.snapshot("claude_badge");

    // alone, /claude asks the server to open the thread
    h.press(KeyCode::KeyT);
    h.type_text("/claude");
    h.press(KeyCode::Enter);
    h.wait_for(&L::marker::<ClaudeThreadView>(), SERVER);
    h.wait_for(&L::marker::<ThreadList>(), SCREEN);
    assert!(
        h.is_visible(&L::marker::<StopClaude>()),
        "Claude works: it can be stopped"
    );
    h.frames(2);
    h.assert_layout_sane();
    h.snapshot("claude_thread");

    h.press(KeyCode::Escape);
    h.wait_until("the thread closed", SCREEN, |w| {
        w.iter_entities()
            .all(|entity| !entity.contains::<ClaudeThreadView>())
    });
    // with the cursor free, a click on the badge opens it again
    h.press(KeyCode::KeyT);
    h.click(&L::marker::<ClaudeBadge>());
    h.wait_for(&L::marker::<ClaudeThreadView>(), SCREEN);
}
