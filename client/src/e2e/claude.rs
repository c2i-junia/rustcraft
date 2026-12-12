//! The threads of Claude (`ui::hud::claude`), as the server tells them: each thread at work has
//! its badge, and a click on it opens the thread in the drawer; the key of the threads opens
//! their list, where Claude comes first, and from which a thread is chosen and Escape leads out
//! step by step. Claude may also hold the hand of the player (`pilot`). Saved with
//! `UI_SNAPSHOTS=1` as `claude_badges`, `claude_list`, `claude_thread` and `claude_piloting`.
//!
//! No message is written here: the integrated server would hand it to the Claude Code of the
//! computer. `server/tests/agent_bridge.rs` covers what becomes of one.

use bevy::input::keyboard::KeyCode;
use bevy::prelude::*;
use shared::claude::{
    Activity, ActivityKind, ClaudeNews, PlanStep, ThreadHead, ThreadId, ThreadLine, ThreadState,
    MAIN_THREAD,
};
use shared::features::FeatureCodec;

use super::game::enter_world;
use super::harness::{Harness, SCREEN, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::network::IncomingFeatureMessage;
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::claude::badges::ClaudeBadge;
use crate::ui::hud::claude::builders::{BuilderBeam, ClaudeBuilder};
use crate::ui::hud::claude::button::ClaudeButton;
use crate::ui::hud::claude::gallery::{LookThumb, PictureView};
use crate::ui::hud::claude::marks::SiteMark;
use crate::ui::hud::claude::notices::AgentEndedToast;
use crate::ui::hud::claude::panel::{ClaudePanel, MessageField, StopThread, ThreadCard};
use crate::ui::hud::claude::pilot::{ClaudePilot, PilotBanner};
use crate::ui::hud::claude::plan::{PlanRow, PlanView};
use crate::ui::hud::claude::scene::ClaudeSpark;
use crate::ui::hud::claude::threads::View;
use crate::ui::hud::claude::transcript::{CallRow, Transcript};
use crate::ui::menus::pause::PauseMenu;
use crate::ui::settings::{ClaudeInWorldChoice, InterfaceSettings};
use crate::ui::widgets::drawer::Drawer;
use crate::ui::widgets::friends_button::FriendsButton;

fn tell(h: &mut Harness, news: impl IntoIterator<Item = ClaudeNews>) {
    for news in news {
        let message = IncomingFeatureMessage(news.encode().unwrap());
        h.world_mut().write_message(message);
    }
}

fn head(id: ThreadId, title: &str, state: ThreadState) -> ClaudeNews {
    ClaudeNews::Thread(ThreadHead {
        id,
        title: title.into(),
        state,
    })
}

fn step(text: &str, agent: Option<ThreadId>) -> PlanStep {
    PlanStep {
        text: text.into(),
        agent,
        state: None,
    }
}

fn line(thread: ThreadId, line: ThreadLine) -> ClaudeNews {
    ClaudeNews::Line { thread, line }
}

fn called(thread: ThreadId, tool: &str, detail: &str) -> ClaudeNews {
    let (tool, detail) = (tool.into(), detail.into());
    line(thread, ThreadLine::Called { tool, detail })
}

/// Whether the last line of the transcript shown is in the window of its list, as it scrolled.
fn last_line_shows(h: &mut Harness) -> bool {
    let list = h.get(&L::marker::<Transcript>());
    let w = h.world();
    let rect = |entity: Entity| {
        let size = w.get::<ComputedNode>(entity).unwrap().size();
        let centre = w.get::<UiGlobalTransform>(entity).unwrap().translation;
        Rect::from_center_size(centre, size)
    };
    let last = w.get::<Children>(list).and_then(|lines| lines.last());
    last.is_some_and(|&last| rect(list).contains(rect(last).center()))
}

/// Waits until the drawer is in place and shows `view`.
fn wait_for_view(h: &mut Harness, view: View) {
    h.wait_until("the drawer on its view", SCREEN, |w| {
        w.try_query::<(&ClaudePanel, &Drawer)>()
            .is_some_and(|mut panels| {
                let mut panels = panels.iter(w);
                panels.any(|(panel, drawer)| panel.view == view && drawer.is_open())
            })
    });
    // the titles are cut to their room as the layout measures them
    h.frames(6);
    h.assert_layout_sane();
}

/// Waits until the drawer slid out.
fn wait_for_no_drawer(h: &mut Harness) {
    h.wait_until("the drawer gone", SCREEN, |w| {
        w.try_query::<&ClaudePanel>()
            .is_some_and(|mut panels| panels.iter(w).next().is_none())
    });
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_threads_of_claude_open_from_their_badge_their_key_and_their_cards() {
    let mut h = enter_world(GameFolder::new().with_world("Claude"), "Claude");
    let (house, tower, dome) = (1, 2, 3);
    tell(
        &mut h,
        [
            head(MAIN_THREAD, "Claude", ThreadState::Working),
            line(
                MAIN_THREAD,
                ThreadLine::Asked("build a small house here, and a tower behind it".into()),
            ),
            line(
                MAIN_THREAD,
                ThreadLine::Said("Two agents are on it: the house, and the tower.".into()),
            ),
            head(
                house,
                "A small wooden house by the lake",
                ThreadState::Working,
            ),
            line(
                house,
                ThreadLine::Asked("Build a house of 7 x 7 at 10 1 4, its door to the east.".into()),
            ),
            line(house, ThreadLine::Said("The walls first.".into())),
            // it looks at the place: the game draws the picture, shown in its transcript
            called(house, "look", ""),
            ClaudeNews::Look {
                ticket: 1,
                from: None,
                at: None,
                thread: Some(house),
            },
            line(
                house,
                ThreadLine::Answered {
                    ok: true,
                    detail: String::new(),
                },
            ),
            called(house, "command", "/fill 2 1 2 6 4 6 oak_planks hollow"),
            line(
                house,
                ThreadLine::Answered {
                    ok: true,
                    detail: "Filled 98 blocks".into(),
                },
            ),
            called(
                house,
                "find",
                r#"{"name":"oak_log","near":[10,64,4],"radius":32}"#,
            ),
            line(
                house,
                ThreadLine::Answered {
                    ok: true,
                    detail: r#"{"found":[[12,64,9],[14,65,3]],"nearest":[12,64,9]}"#.into(),
                },
            ),
            called(
                house,
                "furnish",
                r#"{"at":[10,2,4],"chest":["bread","torch"]}"#,
            ),
            line(
                house,
                ThreadLine::Answered {
                    ok: false,
                    detail: "no chest at 10 2 4: the block there is oak_planks".into(),
                },
            ),
            line(
                house,
                ThreadLine::Said(
                    "The chest goes inside first, then the bread and the torches, by the door \
                     on the east side so that it is the first thing seen on the way in."
                        .into(),
                ),
            ),
            called(house, "build", "58 cells: oak_door@south, glass_pane"),
            // its build half up
            ClaudeNews::Activity(Activity {
                thread: house,
                kind: ActivityKind::Build,
                at: [10.5, 3.5, 4.5],
                area: Some(([7, 1, 1], [13, 6, 7])),
            }),
            head(dome, "Glass dome", ThreadState::Working),
            called(dome, "command", "/fill -20 1 -20 -10 8 -10 glass hollow"),
            line(
                dome,
                ThreadLine::Failed(shared::messages::LangText {
                    key: "claude.missing".into(),
                    args: Vec::new(),
                }),
            ),
            head(dome, "Glass dome", ThreadState::Failed),
            head(tower, "Stone tower", ThreadState::Working),
            called(tower, "blocks", "[-14,1,-4] → [-6,6,4]"),
            line(
                tower,
                ThreadLine::Said("The tower stands, 8 blocks high.".into()),
            ),
            head(tower, "Stone tower", ThreadState::Done),
            line(
                MAIN_THREAD,
                ThreadLine::AgentEnded {
                    title: "Stone tower".into(),
                    state: ThreadState::Done,
                },
            ),
            ClaudeNews::Plan {
                steps: vec![
                    step("The house by the lake", Some(house)),
                    step("The stone tower", Some(tower)),
                    step("The glass dome", Some(dome)),
                    step("Light the path between them", None),
                ],
            },
            head(MAIN_THREAD, "Claude", ThreadState::Done),
        ],
    );
    h.wait_until("the badge of the house", SCREEN, |w| {
        w.try_query::<&ClaudeBadge>()
            .is_some_and(|mut badges| badges.iter(w).any(|badge| badge.0 == house))
    });
    h.frames(6);
    h.assert_layout_sane();
    h.snapshot("claude_badges");

    // alone, /claude asks the server to open the threads
    h.press(KeyCode::KeyT);
    h.type_text("/claude");
    h.press(KeyCode::Enter);
    h.wait_for(&L::marker::<ClaudePanel>(), SERVER);
    wait_for_view(&mut h, View::List);
    let order = |h: &mut Harness| -> Vec<ThreadId> {
        let mut cards: Vec<_> = h
            .world_mut()
            .query::<(&ThreadCard, &UiGlobalTransform)>()
            .iter(h.world())
            .map(|(card, at)| (at.translation.y, card.0))
            .collect();
        cards.sort_by(|a, b| a.0.total_cmp(&b.0));
        cards.into_iter().map(|(_, id)| id).collect()
    };
    assert_eq!(order(&mut h), [MAIN_THREAD, house, tower, dome]);
    // Claude's plan heads the list, a row a step
    assert!(h.is_visible(&L::marker::<PlanView>()));
    assert_eq!(h.count::<PlanRow>(), 4);
    h.snapshot("claude_list");

    // the agent at work comes before the one that ended: one down from Claude
    h.press(KeyCode::ArrowDown);
    h.press(KeyCode::Enter);
    wait_for_view(&mut h, View::Thread(house));
    assert!(last_line_shows(&mut h));
    assert!(
        h.is_visible(&L::marker::<StopThread>()),
        "it works: it can be stopped"
    );
    h.wait_until("the picture in its thumbnail", SCREEN, |w| {
        w.try_query_filtered::<(), (With<LookThumb>, With<ImageNode>)>()
            .is_some_and(|mut thumbs| thumbs.iter(w).next().is_some())
    });
    h.frames(2);
    h.snapshot("claude_thread");
    // a click shows it large, and Escape closes it, back to the thread
    h.click(&L::marker::<LookThumb>());
    h.wait_for(&L::marker::<PictureView>(), SCREEN);
    h.frames(3);
    h.snapshot("claude_picture");
    h.press(KeyCode::Escape);
    h.frames(3);
    assert_eq!(h.count::<PictureView>(), 0);
    wait_for_view(&mut h, View::Thread(house));
    // a call of a tool unfolds under a click, whole, with its answer
    let calls = h.find(&L::marker::<CallRow>());
    let call = calls[0];
    let unfolded = h.world().get::<CallRow>(call).unwrap().unfolded;
    let display = |h: &mut Harness| h.world().get::<Node>(unfolded).unwrap().display;
    assert_eq!(display(&mut h), Display::None, "folded at first");
    h.click_entity(call, MouseButton::Left);
    h.frames(4);
    assert_eq!(display(&mut h), Display::Flex, "unfolded by the click");
    h.assert_layout_sane();
    h.snapshot("claude_thread_unfolded");
    // it stays at its end as the lines come, more than it holds
    let more = (0..60).map(|step| line(house, ThreadLine::Said(format!("Step {step}."))));
    tell(&mut h, more);
    h.frames(4);
    assert!(last_line_shows(&mut h));
    h.snapshot("claude_thread_long");
    // unless the player scrolled up to read
    h.hover(&L::marker::<Transcript>());
    h.scroll(3.0);
    h.frames(3);
    assert!(!last_line_shows(&mut h));
    tell(&mut h, [line(house, ThreadLine::Said("One more.".into()))]);
    h.frames(4);
    assert!(!last_line_shows(&mut h));

    // Escape leads back to the list, where Stop stops the thread and opens nothing
    h.press(KeyCode::Escape);
    wait_for_view(&mut h, View::List);
    h.click(&L::marker::<StopThread>());
    h.frames(3);
    wait_for_view(&mut h, View::List);
    tell(
        &mut h,
        [head(
            house,
            "A small wooden house by the lake",
            ThreadState::Stopped,
        )],
    );
    h.wait_until("a toast of the agent that ended", SCREEN, |w| {
        w.try_query::<&AgentEndedToast>()
            .is_some_and(|mut toasts| toasts.iter(w).any(|toast| toast.0 == house))
    });
    h.wait_until("no Stop on a thread that ended", SCREEN, |w| {
        w.try_query::<(&StopThread, &Node)>()
            .is_some_and(|mut stops| stops.iter(w).all(|(_, node)| node.display == Display::None))
    });

    // then out of the drawer, which its key opens again
    h.press(KeyCode::Escape);
    wait_for_no_drawer(&mut h);
    h.press(KeyCode::F12);
    wait_for_view(&mut h, View::List);
    assert!(h.is_visible(&L::marker::<MessageField>()));
    h.press(KeyCode::Escape);
    wait_for_no_drawer(&mut h);

    // the pause menu has its button under that of the friends, which opens the drawer in place
    // of the menu: it closes, and the drawer stays over the game
    h.press(KeyCode::Escape);
    let claude = L::marker::<ClaudeButton>().within(L::marker::<PauseMenu>());
    h.wait_for(&claude, SCREEN);
    h.frames(4);
    h.assert_layout_sane();
    h.snapshot("claude_pause");
    let friends = L::marker::<FriendsButton>();
    assert!(h.center_of(&friends).y < h.center_of(&claude).y);
    h.click(&claude);
    wait_for_view(&mut h, View::List);
    assert_eq!(h.count::<PauseMenu>(), 0, "the menu gave way to the drawer");
    h.snapshot("claude_list_from_pause");
    h.press(KeyCode::Escape);
    wait_for_no_drawer(&mut h);
    assert_eq!(
        h.count::<PauseMenu>(),
        0,
        "back to the game, not to the menu"
    );
}

/// How many entities have the component `C`.
fn how_many<C: Component>(w: &World) -> usize {
    w.try_query::<&C>()
        .map_or(0, |mut found| found.iter(w).count())
}

/// The work of the threads in the world (`ui::hud::claude::scene`): Claude's spark once it was
/// spoken to, a builder, a beam and a mark on the minimap for an agent that builds, gone once it
/// ended, and none of it while the player hides it. Saved with `UI_SNAPSHOTS=1` as
/// `claude_world` and `claude_world_behind`.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_work_of_claude_shows_in_the_world_until_it_ends_or_is_hidden() {
    let mut h = enter_world(GameFolder::new().with_world("Claude"), "Claude");
    h.frames(10);
    assert_eq!(
        how_many::<ClaudeSpark>(h.world()),
        0,
        "no spark before a talk"
    );

    // a site a few blocks ahead of the player, where its agent lays a layer
    let player = h
        .world_mut()
        .query_filtered::<&Transform, With<CurrentPlayerMarker>>()
        .single(h.world())
        .unwrap()
        .translation;
    let site = player.floor().as_ivec3() + IVec3::new(0, 0, -16);
    let layer = Activity {
        thread: 1,
        kind: ActivityKind::Build,
        at: (site.as_vec3() + Vec3::new(2.5, 0.5, 2.5)).to_array(),
        area: Some((site.to_array(), (site + IVec3::new(4, 5, 4)).to_array())),
    };
    tell(
        &mut h,
        [
            head(MAIN_THREAD, "Claude", ThreadState::Working),
            head(1, "A tower", ThreadState::Working),
            ClaudeNews::Activity(layer.clone()),
            // the work of a thread never told of is left alone
            ClaudeNews::Activity(Activity {
                thread: 9,
                ..layer.clone()
            }),
        ],
    );
    h.wait_until("the spark, a builder, its beam and its mark", SCREEN, |w| {
        how_many::<ClaudeSpark>(w) == 1
            && how_many::<ClaudeBuilder>(w) == 1
            && how_many::<BuilderBeam>(w) == 1
            && how_many::<SiteMark>(w) == 1
    });
    // the builder flies there
    h.frames(90);
    h.snapshot("claude_world");
    // from behind the player, its spark over its shoulder
    h.key_down(KeyCode::F5);
    h.frames(1);
    h.key_up(KeyCode::F5);
    h.frames(20);
    h.snapshot("claude_world_behind");
    let builder = h
        .world_mut()
        .query::<(&ClaudeBuilder, &Transform)>()
        .single(h.world())
        .map(|(builder, at)| (builder.thread, at.translation))
        .unwrap();
    assert_eq!(builder.0, 1);
    let site_middle = site.as_vec3() + Vec3::splat(2.5);
    assert!(
        builder.1.distance(site_middle) < player.distance(site_middle),
        "it left the player for the site"
    );

    // once the agent ended, the builder and the beam go, and the spark stays
    tell(&mut h, [head(1, "A tower", ThreadState::Done)]);
    h.wait_until("the builder and its beam gone", SCREEN, |w| {
        how_many::<ClaudeBuilder>(w) == 0
            && how_many::<BuilderBeam>(w) == 0
            && how_many::<SiteMark>(w) == 0
    });
    assert_eq!(how_many::<ClaudeSpark>(h.world()), 1);

    // the setting hides all of it, and shows it again
    let again = Activity { thread: 2, ..layer };
    tell(
        &mut h,
        [
            head(2, "A wall", ThreadState::Working),
            ClaudeNews::Activity(again),
        ],
    );
    h.wait_until("the builder of another agent", SCREEN, |w| {
        how_many::<ClaudeBuilder>(w) == 1
    });
    let mut settings = h.world_mut().resource_mut::<InterfaceSettings>();
    settings.claude_in_world = ClaudeInWorldChoice::Off;
    h.wait_until("nothing of Claude in the world", SCREEN, |w| {
        how_many::<ClaudeSpark>(w)
            + how_many::<ClaudeBuilder>(w)
            + how_many::<BuilderBeam>(w)
            + how_many::<SiteMark>(w)
            == 0
    });
    h.frames(10);
    assert_eq!(how_many::<ClaudeBuilder>(h.world()), 0, "it stays hidden");
    let mut settings = h.world_mut().resource_mut::<InterfaceSettings>();
    settings.claude_in_world = ClaudeInWorldChoice::On;
    h.wait_until("the spark and the builder back", SCREEN, |w| {
        how_many::<ClaudeSpark>(w) == 1 && how_many::<ClaudeBuilder>(w) == 1
    });
}

/// The key that talks to Claude (`ui::hud::claude::ask`): the drawer over the game, not the pause
/// menu, with the field that writes to Claude taking the keys; Escape closes it, back to the game.
/// Saved with `UI_SNAPSHOTS=1` as `claude_ask`.
///
/// Nothing is sent: the integrated server would hand it to the Claude Code of the computer.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_key_of_claude_opens_its_drawer_ready_to_write_over_the_game() {
    let mut h = enter_world(GameFolder::new().with_world("Claude"), "Claude");
    h.frames(10);
    h.press(KeyCode::Period);
    wait_for_view(&mut h, View::List);
    h.frames(4);
    assert_eq!(h.focused(), h.get(&L::marker::<MessageField>()));
    h.type_text("a well by the oak");
    h.frames(2);
    h.assert_layout_sane();
    h.snapshot("claude_ask");
    assert_eq!(h.count::<PauseMenu>(), 0);

    h.press(KeyCode::Escape);
    wait_for_no_drawer(&mut h);
    assert_eq!(h.count::<PauseMenu>(), 0, "Escape closed the drawer only");
    // and it opens again
    h.press(KeyCode::Period);
    wait_for_view(&mut h, View::List);
}

fn player_position(h: &mut Harness) -> Vec3 {
    h.world_mut()
        .query_filtered::<&Transform, With<CurrentPlayerMarker>>()
        .single(h.world())
        .unwrap()
        .translation
}

fn yaw(h: &mut Harness) -> f32 {
    h.world_mut()
        .query::<&crate::camera::CameraController>()
        .single(h.world())
        .unwrap()
        .angle_x
}

/// A frame of Claude's hand: walking forward, looking toward `yaw`.
fn walking(yaw: f32) -> ClaudeNews {
    ClaudeNews::Pilot(Box::new(shared::messages::PlayerFrameInput {
        inputs: [shared::messages::NetworkAction::MoveForward]
            .into_iter()
            .collect(),
        camera: Transform::from_rotation(Quat::from_rotation_y(yaw)),
        ..default()
    }))
}

/// Plays `frames` frames of the game, Claude sending a frame of its hand at each.
fn pilot_for(h: &mut Harness, frames: usize, yaw: f32) {
    for _ in 0..frames {
        tell(h, [walking(yaw)]);
        h.frames(1);
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn claude_walks_the_player_until_a_key_of_its_own_takes_the_hand_back() {
    let mut h = enter_world(GameFolder::new().with_world("Claude"), "Claude");
    h.frames(10);
    let turned = 1.0;
    assert!(
        (yaw(&mut h) - turned).abs() > 0.1,
        "the view starts elsewhere"
    );
    let start = player_position(&mut h);

    tell(&mut h, [ClaudeNews::Piloting(true)]);
    pilot_for(&mut h, 40, turned);
    // the view turned as Claude looks, and the player walked that way
    assert!((yaw(&mut h) - turned).abs() < 1e-3, "{}", yaw(&mut h));
    let ahead = Quat::from_rotation_y(turned) * Vec3::NEG_Z;
    let walked = player_position(&mut h) - start;
    assert!(walked.dot(ahead) > 1.0, "walked {walked} along {ahead}");
    assert_eq!(h.count::<PilotBanner>(), 1);
    h.assert_layout_sane();
    h.snapshot("claude_piloting");

    // the key of Claude opens its drawer without taking the hand back, and Escape closes it
    h.press(KeyCode::Period);
    wait_for_view(&mut h, View::List);
    pilot_for(&mut h, 4, turned);
    h.press(KeyCode::Escape);
    wait_for_no_drawer(&mut h);
    pilot_for(&mut h, 4, turned);
    assert!(h.world().resource::<ClaudePilot>().holds());

    // a key of the player's own takes it back, and Claude's frames are no longer played
    let left = h.world().resource::<crate::state::KeyMap>().map
        [&crate::input::data::GameAction::MoveLeft][0];
    h.press(left);
    h.frames(1);
    assert!(!h.world().resource::<ClaudePilot>().holds());
    h.wait_until("the banner gone", SCREEN, |w| {
        w.try_query::<&PilotBanner>()
            .is_some_and(|mut banners| banners.iter(w).next().is_none())
    });
    pilot_for(&mut h, 10, -turned);
    assert!(
        (yaw(&mut h) + turned).abs() > 0.1,
        "the view stays the player's"
    );
}
