//! Pictures of The Descent, Bed Wars, Skyblock, The Skyway, The Orb and The Room Without Up
//! (`games/descent/`, `games/bedwars/`, `games/skyblock/`, `games/skyway/`, `games/orb/`,
//! `games/weightless/`, built by `just build-mods descent bedwars skyblock skyway orb
//! weightless`), each on a
//! server of its pack off the network, for a human to look at: the camp, the card, the first level,
//! its guardian awake, its brazier and cairn, and the results of a run lost; for each map of Bed
//! Wars, a base close and whole, the bars and panel of a round, the shops, the middle, an island of
//! diamonds and the map from above, and the moments that come late (the titles of a bed broken, a
//! final kill and a victory, the dragons); a home island of Skyblock, its generator, its merchant's
//! shop, Le Comptoir and the ring of islands; the stages of the Skyway's advanced route; the
//! kick-off of The Orb, the orb thrown by a spell, a goal and the stadium; the room of The Room
//! Without Up from a wall, a shot, a hit, a drift and a corner; a run of La Ligne Rouge
//! (`games/redline/`) to its results, and the ghost of it in the next round.

use web_time::{Duration, Instant};

use bevy::input::mouse::MouseButtonInput;
use bevy::input::ButtonState;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowEvent};

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::locator::Locator as L;
use super::raw_client::RawClient;
use super::seed::GameFolder;
use super::waiting_room::spawn_pack_server_with_ops;
use crate::camera::CameraController;
use crate::mob::Mob;
use crate::player::CurrentPlayerMarker;
use crate::scenery::frost::Frozen;
use crate::state::GameState;
use crate::ui::hud::boss::ModBossBar;
use crate::ui::hud::round_hud::RoundHud;
use crate::ui::hud::round_intro::RoundIntro;
use crate::ui::menus::round_results::RoundResults;
use crate::world::ClientWorldMap;
use shared::world::{BlockId, MobKind};

/// The local player's position.
fn centre(h: &mut Harness) -> Vec3 {
    let world = h.world_mut();
    let player = world
        .query_filtered::<Entity, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap();
    world.get::<Transform>(player).unwrap().translation
}

/// Lets the frames run until the chunks held did not change for two seconds.
fn settle(h: &mut Harness) {
    let mut last = (usize::MAX, Instant::now());
    while last.1.elapsed().as_secs_f64() < 2. {
        h.frames(1);
        let held = h
            .world()
            .resource::<ClientWorldMap>()
            .blocks
            .chunk_positions()
            .count();
        if held != last.0 {
            last = (held, Instant::now());
        }
    }
}

/// The camera, once taken from the player.
#[derive(Component)]
struct Overview;

/// The camera, taken from the player, looking from `from` at `at`.
fn overview(h: &mut Harness, from: Vec3, at: Vec3) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, Or<(With<CameraController>, With<Overview>)>>()
        .single(world)
        .unwrap();
    world
        .entity_mut(camera)
        .remove::<CameraController>()
        .insert(Overview);
    *world.get_mut::<Transform>(camera).unwrap() =
        Transform::from_translation(from).looking_at(at, Vec3::Y);
    settle(h);
}

/// The camera given back to the player, after `overview`.
fn to_the_player(h: &mut Harness) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<Overview>>()
        .single(world)
        .unwrap();
    world
        .entity_mut(camera)
        .remove::<Overview>()
        .insert(CameraController::default());
    h.frames(10);
}

/// Turns the player's eyes toward `at`.
fn look_at(h: &mut Harness, at: Vec3) {
    let world = h.world_mut();
    let mut cameras = world.query::<(&GlobalTransform, &mut CameraController)>();
    let (transform, mut controller) = cameras.single_mut(world).unwrap();
    let way = at - transform.translation();
    let flat = Vec2::new(way.x, way.z).length();
    controller.angle_x = (-way.x).atan2(-way.z);
    controller.angle_y = (-way.y).atan2(flat);
    h.frames(10);
}

/// A click of the right button, which the world reads as a use of the block looked at.
fn right_click(h: &mut Harness) {
    click(h, MouseButton::Right, 3);
}

/// A press of `button`, held `held` frames, then its release.
fn click(h: &mut Harness, button: MouseButton, held: usize) {
    let window = h
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(h.world())
        .unwrap();
    for (state, held) in [(ButtonState::Pressed, held), (ButtonState::Released, 1)] {
        let input = MouseButtonInput {
            button,
            state,
            window,
        };
        h.world_mut().write_message(input);
        h.world_mut()
            .write_message(WindowEvent::MouseButtonInput(input));
        h.frames(held);
    }
}

/// Alone in The Descent: the camp where the cordée waits, the card of the run, the first level
/// from its entry with the ember's bar, its guardian awake past the threshold, the brazier and
/// the cairn from above the hall, and the results of the run lost (a fall out of the world, the
/// last one standing). Saved with `UI_SNAPSHOTS=1`, as `descent_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_the_descent() {
    // the player an operator, to put itself where a picture needs it (`/tp`)
    let addr = spawn_pack_server_with_ops("descent", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 8)")
        .with_servers(&[("Descent", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Descent");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    settle(&mut h);
    h.snapshot("descent_camp");

    // ready alone: the card, then the first level from its entry, the ember's bar at the top
    h.press(KeyCode::KeyG);
    h.wait_until("the card", SERVER, |w| {
        w.resource::<RoundIntro>().0.is_some()
    });
    h.frames(30);
    h.snapshot("descent_intro");
    h.wait_until("the run", Duration::from_secs(30), |w| {
        w.resource::<RoundHud>().0.is_some() && w.resource::<RoundIntro>().0.is_none()
    });
    h.wait_until("the ember", SERVER, |w| {
        w.resource::<ModBossBar>()
            .0
            .as_ref()
            .is_some_and(|bar| bar.title.key == "descent.ember")
    });
    settle(&mut h);
    h.snapshot("descent_entry");

    // past the threshold: the Hollow King wakes, its bar in place of the ember's
    h.command("/tp 0.5 81 -5.5");
    h.wait_until("the guardian", SERVER, |w| {
        w.resource::<ModBossBar>()
            .0
            .as_ref()
            .is_some_and(|bar| bar.title.key == "descent.guardian.1")
    });
    h.frames(20);
    look_at(&mut h, Vec3::new(0.5, 82.0, -10.5));
    h.snapshot("descent_guardian");

    // the hall from above its entry: the brazier, the cairn, the relics, the threshold
    overview(
        &mut h,
        Vec3::new(-8.5, 86.5, 16.0),
        Vec3::new(3.0, 80.0, 0.0),
    );
    h.snapshot("descent_hall");

    // out of the world, the last one standing: the run is lost, its loot with it
    h.command("/tp 0.5 -400 0.5");
    h.wait_until("the results", Duration::from_secs(30), |w| {
        w.resource::<RoundResults>().0.is_some()
    });
    h.frames(60);
    h.snapshot("descent_results");
}

/// Where the mobs of `kind` are, as the client draws them.
fn mobs_of(w: &World, kind: MobKind) -> Vec<Vec3> {
    let Some(mut mobs) = w.try_query::<(&Mob, &Transform)>() else {
        return Vec::new();
    };
    mobs.iter(w)
        .filter(|(mob, _)| mob.kind == kind)
        .map(|(_, transform)| transform.translation)
        .collect()
}

/// A base in the frame its map lays it in: its spawn (the feet of its players), the way out from
/// the middle of the map and the way to its side (`common::Base` of the pack).
#[derive(Clone, Copy)]
struct Frame {
    spawn: Vec3,
    out: Vec3,
    side: Vec3,
}

impl Frame {
    /// The base whose spawn is at `spawn`: out along the axis it is farthest along.
    fn of(spawn: Vec3) -> Self {
        let out = if spawn.x.abs() > spawn.z.abs() {
            Vec3::X * spawn.x.signum()
        } else {
            Vec3::Z * spawn.z.signum()
        };
        Frame {
            spawn,
            out,
            side: Vec3::new(-out.z, 0., out.x),
        }
    }

    /// The middle of the column `a` out from the spawn and `b` to its side, at height `y`.
    fn at(self, a: f32, b: f32, y: f32) -> Vec3 {
        let at = self.spawn + self.out * a + self.side * b;
        Vec3::new(at.x, y, at.z)
    }
}

/// Lets the frames run until `condition` holds on the client or `secs` pass; whether it held. For
/// the pictures one can do without.
fn poll(h: &mut Harness, secs: u64, condition: impl Fn(&World) -> bool) -> bool {
    let start = Instant::now();
    while !condition(h.world()) {
        if start.elapsed() > Duration::from_secs(secs) {
            return false;
        }
        h.frames(1);
    }
    true
}

/// Walks to the keeper of `kind` nearest `near` and right clicks him, a few heights of his head
/// over his counter, until his shop shows; whether it did.
fn open_keeper(h: &mut Harness, kind: MobKind, near: Vec3) -> bool {
    let keeper = move |w: &World| {
        mobs_of(w, kind)
            .into_iter()
            .filter(|at| at.distance(near) < 12.)
            .min_by(|a, b| a.distance(near).total_cmp(&b.distance(near)))
    };
    if !poll(h, 20, |w| keeper(w).is_some()) {
        return false;
    }
    let shown = |w: &World| w.resource::<crate::ui::menus::shop::ModShop>().0.is_some();
    for i in 0..12 {
        if shown(h.world()) {
            break;
        }
        let head = Vec3::Y * [1.0, 0.8, 1.2][i % 3];
        let at = keeper(h.world()).unwrap();
        look_at(h, at + head);
        let start = Instant::now();
        h.key_down(KeyCode::KeyW);
        while centre(h).distance(at) > 2.8 && start.elapsed() < Duration::from_secs(3) {
            h.frames(1);
        }
        h.key_up(KeyCode::KeyW);
        let at = keeper(h.world()).unwrap();
        look_at(h, at + head);
        right_click(h);
        h.frames(10);
    }
    poll(h, 10, shown)
}

/// A round of Bed Wars on `map`, two a team with the bots, from the base the player is given:
/// the waiting room, the card, the base as the round starts (the bars and the panel of the
/// round), its forge and its keepers with their labels, the base close from its sides (the arch,
/// the nook of the bed, the forge, the stalls), the base from behind, the middle and its tower,
/// an island of diamonds, and the map from above. With `all`, also the two shops tab by tab, a
/// Dream Defender called at the base, a dragon (from its egg) and the bed of the base across
/// broken. Saved with `UI_SNAPSHOTS=1`, as `bedwars_<map>_*`.
fn bed_wars_on(map: &str, all: bool) {
    let addr = spawn_pack_server_with_ops("bedwars", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 10)")
        .with_servers(&[("Game", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Game");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    h.command(&format!("/option map {map}"));
    h.frames(30);
    let shot = |h: &mut Harness, name: &str| h.snapshot(&format!("bedwars_{map}_{name}"));
    settle(&mut h);
    shot(&mut h, "waiting");

    // a friend, then the round: the bots take the other places
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    friend.run_command("/start", SERVER);
    h.press(KeyCode::KeyG);
    h.wait_until("the card", Duration::from_secs(60), |w| {
        w.resource::<RoundIntro>().0.is_some()
    });
    h.frames(60);
    shot(&mut h, "intro");
    h.wait_until("the round", Duration::from_secs(90), |w| {
        w.resource::<RoundHud>().0.is_some() && w.resource::<RoundIntro>().0.is_none()
    });
    h.wait_until("at the base", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.y < 70. && at.translation.xz().length() > 30.)
    });
    settle(&mut h);
    h.frames(60);
    let feet = centre(&mut h);
    let base = Frame::of(Vec3::new(feet.x.floor() + 0.5, 65., feet.z.floor() + 0.5));
    shot(&mut h, "spawn");
    // behind: the bed's nook, the forge and its label
    look_at(&mut h, base.at(8., 0., 66.5));
    h.frames(20);
    shot(&mut h, "spawn_back");
    // to each side: the stalls and the labels of their keepers
    look_at(&mut h, base.at(0., -6., 67.));
    h.frames(20);
    shot(&mut h, "shop_stall");
    look_at(&mut h, base.at(0., 6., 67.));
    h.frames(20);
    shot(&mut h, "upgrades_stall");

    // the base close, before the bots build on it, with no hand in the view: the nook, the
    // arch, the forge, a stall, the base whole from its front and from behind, and its bridge's
    // way to the middle
    h.hide_the_view_model();
    overview(&mut h, base.at(-0.5, 1.5, 67.6), base.at(3.5, 0., 65.5));
    shot(&mut h, "bed");
    overview(&mut h, base.at(-10., -3., 68.), base.at(-4., 0., 67.));
    shot(&mut h, "arch");
    overview(&mut h, base.at(4., 3.5, 68.), base.at(8., 0., 66.));
    shot(&mut h, "forge");
    overview(&mut h, base.at(-3., -1., 67.), base.at(0., -6., 66.));
    shot(&mut h, "stall");
    overview(&mut h, base.at(-16., -12., 76.), base.at(2., 0., 64.));
    shot(&mut h, "base");
    overview(&mut h, base.at(18., 10., 74.), base.at(2., 0., 65.));
    shot(&mut h, "base_back");
    overview(&mut h, base.at(-22., 0., 68.), base.at(-34., 0., 67.));
    shot(&mut h, "toward_middle");
    to_the_player(&mut h);

    if all {
        if open_keeper(&mut h, MobKind::Smith, base.at(0., -6., 65.)) {
            h.frames(20);
            shot(&mut h, "shop_quick");
            // its last cards, scrolled to: the card that edits it
            h.scroll_into_view(&L::text("Edit quick buy"));
            h.hover(&L::text("Edit quick buy"));
            h.scroll(-3.0);
            h.frames(10);
            shot(&mut h, "shop_quick_scrolled");
            for tab in 1..7 {
                h.press(KeyCode::ArrowRight);
                h.frames(20);
                shot(&mut h, &format!("shop_tab{tab}"));
            }
            // the last cards of the utility, scrolled to
            h.scroll_into_view(&L::text("Dream Defender"));
            h.hover(&L::text("Dream Defender"));
            h.scroll(-3.0);
            h.frames(10);
            shot(&mut h, "shop_tab6_scrolled");
            h.press(KeyCode::Escape);
            h.frames(10);
        }
        if open_keeper(&mut h, MobKind::Librarian, base.at(0., 6., 65.)) {
            h.frames(20);
            shot(&mut h, "upgrades");
            h.press(KeyCode::ArrowRight);
            h.frames(20);
            shot(&mut h, "upgrades_traps");
            h.press(KeyCode::Escape);
            h.frames(10);
        }
        // a Dream Defender called at the spawn, from the second slot of the hotbar
        let use_at = |h: &mut Harness, item: &str, feet: Vec3, at: Vec3| {
            h.command(&format!("/give {item} 1"));
            h.command(&format!("/tp {} 65 {}", feet.x, feet.z));
            h.frames(30);
            h.press(KeyCode::Digit2);
            h.frames(5);
            look_at(h, at);
            right_click(h);
        };
        let packs = |w: &World| {
            w.try_query::<&Mob>().map_or(0, |mut mobs| {
                mobs.iter(w).filter(|mob| mob.kind.is_scripted()).count()
            })
        };
        let before = packs(h.world());
        use_at(
            &mut h,
            "dream_defender",
            base.at(-1., 0., 65.),
            base.at(-3., 0., 64.9),
        );
        if poll(&mut h, 10, |w| packs(w) > before) {
            h.frames(60);
            overview(&mut h, base.at(-9., 4., 68.5), base.at(-3., 0., 66.));
            shot(&mut h, "defender");
            to_the_player(&mut h);
        }
        // a compact tower toward the middle from the front of the base, its ladder behind
        use_at(
            &mut h,
            "compact_tower",
            base.at(-6., 0., 65.),
            base.at(-30., 0., 66.6),
        );
        h.frames(80);
        // its ladder, a step behind its pillar, leans on the wall behind it (toward the spawn)
        let ladder = base.at(-5., 0., 66.).floor().as_ivec3();
        let toward = shared::world::BlockDirection::toward(base.out.as_ivec3());
        let laid = h
            .world()
            .resource::<ClientWorldMap>()
            .blocks
            .get_block(ladder)
            .map(|block| (block.id, block.direction));
        assert_eq!(
            laid,
            Some((shared::world::BlockId::Ladder, toward.unwrap()))
        );
        overview(&mut h, base.at(-6.5, 3.5, 67.5), base.at(-4.5, 0., 67.));
        shot(&mut h, "compact_tower");
        overview(&mut h, base.at(-14., 6., 71.), base.at(-6., 0., 68.));
        shot(&mut h, "compact_tower_whole");
        to_the_player(&mut h);
        // a dragon, from its egg, beside the arch
        let before = packs(h.world());
        use_at(
            &mut h,
            "bedwars_dragon_spawn_egg",
            base.at(-1., 2., 65.),
            base.at(-3., 3., 64.9),
        );
        if poll(&mut h, 10, |w| packs(w) > before) {
            h.frames(60);
            // the highest of the mobs of the pack: it flies
            let dragon = h
                .world_mut()
                .query::<(&Mob, &Transform)>()
                .iter(h.world())
                .filter(|(mob, _)| mob.kind.is_scripted())
                .map(|(_, at)| at.translation)
                .max_by(|a, b| a.y.total_cmp(&b.y));
            if let Some(dragon) = dragon {
                overview(&mut h, dragon + Vec3::new(9., 4., 9.), dragon);
                shot(&mut h, "dragon");
                to_the_player(&mut h);
            }
        }
    }

    // the middle and its tower, an island of diamonds, the map from above
    overview(&mut h, Vec3::new(-14., 74., -18.), Vec3::new(0.5, 67., 0.5));
    shot(&mut h, "middle");
    overview(
        &mut h,
        Vec3::new(-22., 71., -26.),
        Vec3::new(-32.5, 65., -32.5),
    );
    shot(&mut h, "diamonds");
    overview(&mut h, Vec3::new(0.5, 160., 40.), Vec3::new(0.5, 60., 0.5));
    shot(&mut h, "above");
    overview(&mut h, Vec3::new(70., 110., 85.), Vec3::new(0., 62., 0.));
    shot(&mut h, "overview");
    friend.leave();
}

#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_bed_wars_forge() {
    bed_wars_on("forge", true);
}

#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_bed_wars_orchard() {
    bed_wars_on("orchard", false);
}

#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_bed_wars_glacier() {
    bed_wars_on("glacier", false);
}

/// Waits for a title or a line under it containing `part` on the screen, then a second for it to
/// fade in; whether it came within `secs`.
fn title(h: &mut Harness, part: &str, secs: u64) -> bool {
    let start = Instant::now();
    while h.find(&L::text_containing(part)).is_empty() {
        if start.elapsed() > Duration::from_secs(secs) {
            return false;
        }
        h.frames(1);
    }
    let shown = Instant::now();
    while shown.elapsed() < Duration::from_secs(1) {
        h.frames(1);
    }
    true
}

/// Where the player called `name` is, as the client draws it.
fn player_at(w: &World, name: &str) -> Option<Vec3> {
    let mut players = w.try_query::<(&shared::players::Player, &GlobalTransform)>()?;
    players
        .iter(w)
        .find(|(player, _)| player.name == name)
        .map(|(_, at)| at.translation())
}

/// The mobs of the pack (the Dream Defenders, the dragons), as the client draws them.
fn pack_mobs(w: &World) -> Vec<Vec3> {
    let Some(mut mobs) = w.try_query::<(&Mob, &Transform)>() else {
        return Vec::new();
    };
    mobs.iter(w)
        .filter(|(mob, _)| mob.kind.is_scripted())
        .map(|(_, at)| at.translation)
        .collect()
}

/// The camera, taken from the player, looking from `from` at `at` at once: for what moves.
fn glance(h: &mut Harness, from: Vec3, at: Vec3) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, Or<(With<CameraController>, With<Overview>)>>()
        .single(world)
        .unwrap();
    world
        .entity_mut(camera)
        .remove::<CameraController>()
        .insert(Overview);
    *world.get_mut::<Transform>(camera).unwrap() =
        Transform::from_translation(from).looking_at(at, Vec3::Y);
    h.frames(3);
}

/// The moments of a round of Bed Wars that come late or by chance, reached with the operators'
/// `/bedwars` (`break <player>`, `skip <seconds>`) in a round of three players alone, one a team,
/// on The Forge: the gallery over the middle seen from a base, close and from below, a Dream
/// Defender and its label, BED DESTROYED and a bed broken, the sudden death and its dragons, a
/// FINAL KILL, then VICTORY. Saved with `UI_SNAPSHOTS=1`, as `bedwars_gallery_*`,
/// `bedwars_defender_label`, `bedwars_titles_*` and `bedwars_dragons*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_bed_wars_moments() {
    let addr = spawn_pack_server_with_ops("bedwars", &["Tester", "Friend", "Third"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 10)")
        .with_servers(&[("Game", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Game");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    // three alone, each its base, no bot
    h.command("/seats off");
    h.command("/option map forge");
    h.command("/option team_size solo");
    h.frames(30);
    settle(&mut h);
    h.snapshot("bedwars_gallery_inside");
    let friend = RawClient::join(addr, 77, Some("Friend"));
    let third = RawClient::join(addr, 78, Some("Third"));
    friend.wait_ready(SERVER);
    third.wait_ready(SERVER);
    friend.run_command("/start", SERVER);
    third.run_command("/start", SERVER);
    h.press(KeyCode::KeyG);
    h.wait_until("the round", Duration::from_secs(90), |w| {
        w.resource::<RoundHud>().0.is_some() && w.resource::<RoundIntro>().0.is_none()
    });
    h.wait_until("at the base", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.y < 70. && at.translation.xz().length() > 30.)
    });
    settle(&mut h);
    let feet = centre(&mut h);
    let base = Frame::of(Vec3::new(feet.x.floor() + 0.5, 65., feet.z.floor() + 0.5));

    // the gallery: from the base, close over its rail, from under it, and from far
    h.hide_the_view_model();
    look_at(&mut h, Vec3::new(0.5, 100., 0.5));
    h.snapshot("bedwars_gallery_from_base");
    overview(&mut h, Vec3::new(14., 106., 17.), Vec3::new(0.5, 100., 0.5));
    h.snapshot("bedwars_gallery_close");
    overview(&mut h, Vec3::new(12., 86., 16.), Vec3::new(0.5, 97., 0.5));
    h.snapshot("bedwars_gallery_below");
    overview(&mut h, Vec3::new(70., 110., 85.), Vec3::new(0., 62., 0.));
    h.snapshot("bedwars_gallery_overview");
    to_the_player(&mut h);

    // a Dream Defender called before the arch, its label over it
    h.command(&format!(
        "/tp {} 65 {}",
        base.at(-6., 0., 0.).x,
        base.at(-6., 0., 0.).z
    ));
    h.command("/give dream_defender 1");
    h.frames(30);
    h.press(KeyCode::Digit2);
    h.frames(5);
    look_at(&mut h, base.at(-8., 0., 64.9));
    right_click(&mut h);
    if poll(&mut h, 10, |w| !pack_mobs(w).is_empty()) {
        // its label, set once a second
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            h.frames(1);
        }
        // from the player's eyes at the front of the island: the labels turn to the player's
        // camera only
        let front = base.at(-6.5, 3., 65.);
        h.command(&format!("/tp {} 65 {}", front.x, front.z));
        h.frames(30);
        let defender = pack_mobs(h.world())[0];
        look_at(&mut h, defender + Vec3::Y * 1.8);
        h.frames(10);
        h.snapshot("bedwars_defender_label");
    }
    h.press(KeyCode::Digit1);
    look_at(&mut h, base.at(-30., 0., 70.));

    // BED DESTROYED, by Friend; then Friend's broken
    friend.run_command("/bedwars break Tester", SERVER);
    if title(&mut h, "BED DESTROYED", 10) {
        h.snapshot("bedwars_titles_bed_destroyed");
    }
    h.command("/bedwars break Friend");
    if title(&mut h, "You broke the bed", 10) {
        h.snapshot("bedwars_titles_bed_broken");
    }

    // the sudden death, at 10:32: the dragons (none hurts the players meanwhile)
    h.command("/gamemode creative");
    friend.run_command("/gamemode creative", SERVER);
    third.run_command("/gamemode creative", SERVER);
    let now = friend.run_command("/bedwars skip 1", SERVER);
    let clock = now.rsplit(['\u{1F}', ' ']).next().unwrap_or_default();
    let secs = clock
        .split_once(':')
        .and_then(|(m, s)| Some(m.parse::<u64>().ok()? * 60 + s.parse::<u64>().ok()?))
        .unwrap_or_else(|| panic!("the clock of the round: {now:?}"));
    friend.run_command(&format!("/bedwars skip {}", 632 - secs), SERVER);
    if title(&mut h, "SUDDEN DEATH", 10) {
        h.snapshot("bedwars_titles_sudden_death");
    }
    let flying = |w: &World| pack_mobs(w).into_iter().filter(|at| at.y > 70.).count();
    if poll(&mut h, 15, |w| flying(w) >= 3) {
        // a while for them to fly off their bases
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            h.frames(1);
        }
        let dragons: Vec<Vec3> = pack_mobs(h.world())
            .into_iter()
            .filter(|at| at.y > 70.)
            .collect();
        let near = dragons
            .iter()
            .copied()
            .min_by(|a, b| a.distance(feet).total_cmp(&b.distance(feet)))
            .unwrap();
        look_at(&mut h, near);
        h.snapshot("bedwars_dragons");
        glance(&mut h, near + Vec3::new(16., 6., 16.), near);
        h.snapshot("bedwars_dragons_close");
        glance(&mut h, Vec3::new(60., 105., 75.), Vec3::new(0., 70., 0.));
        h.snapshot("bedwars_dragons_above");
        to_the_player(&mut h);
    }

    // a FINAL KILL: Friend struck, then into the void, its bed gone
    h.command("/gamemode survival");
    friend.run_command("/gamemode survival", SERVER);
    let feet = centre(&mut h);
    let before = feet + (base.at(-30., 0., feet.y) - feet).normalize() * 2.0;
    friend.run_command(
        &format!("/tp {} {} {}", before.x, feet.y - 0.9, before.z),
        SERVER,
    );
    poll(&mut h, 10, |w| {
        player_at(w, "Friend").is_some_and(|at| at.distance(before) < 2.)
    });
    for _ in 0..4 {
        if let Some(at) = player_at(h.world(), "Friend") {
            look_at(&mut h, at + Vec3::Y * 0.3);
        }
        click(&mut h, MouseButton::Left, 2);
        h.frames(12);
    }
    friend.run_command(&format!("/tp {} 20 {}", before.x, before.z), SERVER);
    if title(&mut h, "FINAL KILL", 10) {
        h.snapshot("bedwars_titles_final_kill");
    }

    // the last one out: VICTORY
    third.run_command("/gamemode survival", SERVER);
    third.run_command("/tp 0 20 0", SERVER);
    if title(&mut h, "VICTORY", 15) {
        h.snapshot("bedwars_titles_victory");
    }
    friend.leave();
    third.leave();
}

/// The cell `(a, b)` of the frame of the Skyblock island centred on `(52 * side, 0)` (`common`'s
/// `Island::at`: `a` out from the middle, `b` to its side), at the height `y`.
fn skyblock_cell(side: f32, a: f32, b: f32, y: f32) -> Vec3 {
    Vec3::new(52.0 * side + side * a + 0.5, y, side * b + 0.5)
}

/// Skyblock, with bots on the islands nobody holds: Le Comptoir where the players wait, then a
/// home island from its spawn as the round goes (the top bar and the side panel), its generator,
/// the merchant's shop and each of its tabs, the island from above its tree and from its
/// generator's side, Le Comptoir from its deck and the ring from above. Saved with
/// `UI_SNAPSHOTS=1`, as `skyblock_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_skyblock() {
    let addr = spawn_pack_server_with_ops("skyblock", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 10)")
        .with_servers(&[("Skyblock", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Skyblock");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    settle(&mut h);
    h.snapshot("skyblock_waiting");

    // a friend, then the round: the bots take the other islands
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    friend.run_command("/start", SERVER);
    h.press(KeyCode::KeyG);
    // the card over the turn of the camera about the ring
    h.wait_until("the card", Duration::from_secs(30), |w| {
        w.resource::<RoundIntro>().0.is_some()
    });
    h.frames(60);
    h.snapshot("skyblock_intro");
    h.wait_until("the round", Duration::from_secs(60), |w| {
        w.resource::<RoundHud>().0.is_some() && w.resource::<RoundIntro>().0.is_none()
    });
    // on a home island, on the axis x: its side of the middle
    h.wait_until("at home", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.x.abs() > 40.)
    });
    let side = centre(&mut h).x.signum();
    settle(&mut h);
    h.frames(60);
    h.snapshot("skyblock_home");

    // the generator, then the merchant in his stall
    look_at(&mut h, skyblock_cell(side, -3., 3., 65.5));
    h.snapshot("skyblock_generator");
    let merchant = move |w: &World| {
        mobs_of(w, MobKind::Farmer)
            .into_iter()
            .find(|at| at.x.signum() == side && at.x.abs() > 40. && at.z.abs() < 8.)
    };
    h.wait_until("the merchant", SERVER, |w| merchant(w).is_some());
    // his head, just over his counter
    let at = merchant(h.world()).unwrap();
    look_at(&mut h, at + Vec3::Y);
    h.snapshot("skyblock_stall");
    let shown = |w: &World| w.resource::<crate::ui::menus::shop::ModShop>().0.is_some();
    // a few heights of his head, from his chin up
    for i in 0..12 {
        if shown(h.world()) {
            break;
        }
        let head = Vec3::Y * [1.0, 0.8, 1.2][i % 3];
        let at = merchant(h.world()).unwrap();
        look_at(&mut h, at + head);
        let start = Instant::now();
        h.key_down(KeyCode::KeyW);
        while centre(&mut h).distance(at) > 2.8 && start.elapsed() < Duration::from_secs(3) {
            h.frames(1);
        }
        h.key_up(KeyCode::KeyW);
        let at = merchant(h.world()).unwrap();
        look_at(&mut h, at + head);
        right_click(&mut h);
        h.frames(10);
    }
    h.wait_until("the shop", SERVER, shown);
    h.frames(20);
    h.snapshot("skyblock_shop_challenges");
    // the next tabs, by the key of the tabs (the hint of the footer reads "Buy" too)
    for name in [
        "skyblock_shop_sell",
        "skyblock_shop_buy",
        "skyblock_shop_upgrades",
        "skyblock_shop_showcase",
    ] {
        h.press(KeyCode::ArrowRight);
        h.frames(20);
        h.snapshot(name);
    }
    h.press(KeyCode::Escape);
    h.frames(10);

    // the island from beyond its tree, from its generator's side, Le Comptoir, the ring, with no
    // pickaxe in the view
    h.hide_the_view_model();
    overview(
        &mut h,
        skyblock_cell(side, 13., -11., 75.),
        skyblock_cell(side, 0., 0., 64.),
    );
    h.snapshot("skyblock_island");
    overview(
        &mut h,
        skyblock_cell(side, -9., 12., 70.),
        skyblock_cell(side, -1., 0., 64.),
    );
    h.snapshot("skyblock_island_generator_side");
    overview(&mut h, Vec3::new(9., 70., 11.), Vec3::new(0.5, 64., 0.5));
    h.snapshot("skyblock_comptoir");
    overview(&mut h, Vec3::new(0.5, 130., 45.), Vec3::new(0.5, 58., 0.5));
    h.snapshot("skyblock_ring");
    overview(&mut h, Vec3::new(30., 50., 40.), Vec3::new(0., 62., 0.));
    h.snapshot("skyblock_below");
}

/// A number triple of a saved map of the Skyway, read from its text after `key`: its `size:` or
/// one of its marks (`"start":`).
fn map_triple(text: &str, key: &str) -> IVec3 {
    let rest = &text[text.find(key).unwrap_or_else(|| panic!("no {key}")) + key.len()..];
    let inside = &rest[rest.find('(').unwrap() + 1..rest.find(')').unwrap()];
    let n: Vec<i32> = inside
        .split(',')
        .map(|n| n.trim().parse().unwrap())
        .collect();
    IVec3::new(n[0], n[1], n[2])
}

/// The stages of the Skyway's advanced route as its gameplay lays them (`common::lay`), from its
/// gold start at (10, 64, -24): each stage's lowest corner, its size, and the feet on the pad it
/// starts from.
fn skyway_stages() -> Vec<(IVec3, IVec3, Vec3)> {
    let maps = shared::paths::source_games().join("skyway/maps");
    let mut names: Vec<_> = std::fs::read_dir(&maps)
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("adv-"))
        .collect();
    names.sort();
    let feet = |at: IVec3| Vec3::new(at.x as f32 + 0.5, at.y as f32 + 1.0, at.z as f32 + 0.5);
    let (mut centre, mut half) = (IVec3::new(10, 64, -24), 2);
    let mut stages = Vec::new();
    for name in names {
        let text = std::fs::read_to_string(maps.join(name)).unwrap();
        let start = map_triple(&text, "\"start\":");
        let corner = IVec3::new(
            centre.x + half + 1 - start.x,
            centre.y + 1 - start.y,
            centre.z - start.z,
        );
        stages.push((corner, map_triple(&text, "size:"), feet(centre)));
        (centre, half) = (corner + map_triple(&text, "\"checkpoint\":") - IVec3::Y, 1);
    }
    stages
}

/// The Skyway's advanced route, alone: the waiting room with the route chosen, then each of its
/// thirteen stages from above its south side, the player put on the pad it starts from, the
/// stage's title and gear line over the picture. The player an operator, to go from stage to
/// stage (`/tp`). Saved with `UI_SNAPSHOTS=1`, as `skyway_advanced_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_the_skyway_advanced() {
    let addr = spawn_pack_server_with_ops("skyway", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 16)")
        .with_servers(&[("Skyway", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Skyway");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.command("/option route advanced");
    h.wait_for(&L::text("[G] Ready"), SERVER);
    h.frames(30);
    h.snapshot("skyway_advanced_room");
    h.press(KeyCode::KeyG);
    h.wait_until("the race", Duration::from_secs(30), |w| {
        w.resource::<RoundHud>().0.is_some() && w.resource::<RoundIntro>().0.is_none()
    });
    for (stage, (corner, size, pad)) in skyway_stages().into_iter().enumerate() {
        h.command(&format!("/tp {} {} {}", pad.x, pad.y, pad.z));
        h.wait_until("on the pad", SERVER, |w| {
            let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
            players
                .as_mut()
                .and_then(|q| q.single(w).ok())
                .is_some_and(|at| at.translation.distance(pad) < 3.)
        });
        let middle = corner.as_vec3() + size.as_vec3() * Vec3::new(0.5, 0.4, 0.5);
        let back = (size.x as f32 * 0.5).max(24.);
        let from = middle + Vec3::new(0., size.y as f32 * 0.3 + 10., -back);
        overview(&mut h, from, middle);
        h.snapshot(&format!("skyway_advanced_{:02}", stage + 1));
    }
}

/// A duel of The Orb (`games/orb/`, built by `just build-mods orb`): the kick-off from the
/// player's half, the orb on the centre spot, the orb thrown by the glyph ready in the staff, the
/// goal of Givre from the pitch, and the stadium from above. Saved with `UI_SNAPSHOTS=1`, as
/// `orb_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_the_orb() {
    let addr = spawn_pack_server_with_ops("orb", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 8)")
        .with_servers(&[("The Orb", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("The Orb");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_for(&L::text("[G] Ready"), SERVER);
    // a friend, then the round of a duel, past its card
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    friend.run_command("/start", SERVER);
    h.press(KeyCode::KeyG);
    h.wait_until("the round", Duration::from_secs(60), |w| {
        w.resource::<RoundHud>()
            .0
            .as_ref()
            .is_some_and(|hud| hud.entries.len() == 2)
            && w.resource::<RoundIntro>().0.is_none()
    });
    h.wait_until("on the pitch", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.y < 70.)
    });
    settle(&mut h);
    h.snapshot("orb_kickoff");
    // the orb drops on the centre spot after the countdown
    h.wait_until("the orb", Duration::from_secs(10), |w| {
        !mobs_of(w, MobKind::EtherOrb).is_empty()
    });
    h.frames(60);
    let orb = mobs_of(h.world(), MobKind::EtherOrb)[0];
    look_at(&mut h, orb);
    h.snapshot("orb_centre");
    // the glyph ready in the staff, cast at it: the orb flies
    right_click(&mut h);
    h.frames(45);
    let thrown = mobs_of(h.world(), MobKind::EtherOrb)[0];
    h.snapshot("orb_shot");
    assert!(
        thrown.distance(orb) > 1.0,
        "the orb moved: {orb} → {thrown}"
    );
    // the goal of Givre from the pitch, then the stadium from above
    overview(
        &mut h,
        Vec3::new(16.0, 68.0, 6.0),
        Vec3::new(32.0, 66.0, 0.5),
    );
    h.snapshot("orb_goal");
    overview(
        &mut h,
        Vec3::new(-40.0, 105.0, 45.0),
        Vec3::new(0.0, 62.0, 0.0),
    );
    h.snapshot("orb_overview");
}

/// A duel of The Room Without Up (`games/weightless/`, built by `just build-mods weightless`):
/// the window of the room from the gallery, its card, the start held to Braise's wall, an arrow
/// loosed at the player across, its hit, a drift off the wall, the room from a corner, then the
/// first player a bot's arrow freezes, in its ice from near and from the local player's eyes,
/// and the frost over the local screen when the local player is frozen. Saved with
/// `UI_SNAPSHOTS=1`, as `weightless_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_the_room_without_up() {
    let addr = spawn_pack_server_with_ops("weightless", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 8)")
        .with_servers(&[("The Room", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("The Room");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_for(&L::lang("waiting_room.ready"), SERVER);
    // the room's window over the gallery
    settle(&mut h);
    look_at(&mut h, Vec3::new(0.5, 100.0, 0.5));
    h.snapshot("weightless_gallery");
    // a friend, then the round of a duel, past its card
    let friend = RawClient::join(addr, 77, Some("Friend"));
    friend.wait_ready(SERVER);
    friend.run_command("/start", SERVER);
    h.press(KeyCode::KeyG);
    // its card, the countdown beating under it
    h.wait_until("the card", Duration::from_secs(60), |w| {
        w.resource::<RoundIntro>()
            .0
            .as_ref()
            .is_some_and(|intro| intro.countdown.is_some_and(|beat| beat > 0))
    });
    h.frames(10);
    h.snapshot("weightless_intro");
    h.wait_until("the round", Duration::from_secs(60), |w| {
        w.resource::<RoundHud>()
            .0
            .as_ref()
            .is_some_and(|hud| hud.entries.len() == 2)
            && w.resource::<RoundIntro>().0.is_none()
    });
    h.wait_until("in the room", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.y > 80.)
    });
    settle(&mut h);
    h.snapshot("weightless_wall");
    // the bow drawn at the player straight across, loosed, and its hit
    click(&mut h, MouseButton::Right, 40);
    h.frames(12);
    h.snapshot("weightless_shot");
    h.frames(30);
    h.snapshot("weightless_hit");
    // a jump lets the wall go: the player drifts into the room
    h.key_down(KeyCode::Space);
    h.frames(4);
    h.key_up(KeyCode::Space);
    h.frames(90);
    h.snapshot("weightless_drift");
    // the room from a corner
    overview(
        &mut h,
        Vec3::new(-18.0, 119.0, 17.0),
        Vec3::new(0.0, 101.0, 0.0),
    );
    h.snapshot("weightless_room");
    // the first player frozen, seen at once (its ice breaks after a few seconds of the clock)
    h.wait_until("a player frozen", Duration::from_secs(120), |w| {
        let mut frozen = w.try_query_filtered::<(), (With<Frozen>, Without<CurrentPlayerMarker>)>();
        frozen.as_mut().is_some_and(|q| q.iter(w).next().is_some())
    });
    h.frames(3);
    let at = {
        let world = h.world_mut();
        let mut frozen = world
            .query_filtered::<&GlobalTransform, (With<Frozen>, Without<CurrentPlayerMarker>)>();
        frozen.iter(world).next().unwrap().translation()
    };
    let camera = |h: &mut Harness, from: Vec3| {
        let world = h.world_mut();
        let mut cameras = world.query_filtered::<&mut Transform, With<Overview>>();
        *cameras.single_mut(world).unwrap() =
            Transform::from_translation(from).looking_at(at, Vec3::Y);
        h.frames(2);
    };
    let toward_middle = (Vec3::new(0.0, 101.0, 0.0) - at).normalize_or(Vec3::X);
    camera(&mut h, at + toward_middle * 3.5 + Vec3::Y * 0.8);
    h.snapshot("weightless_frozen");
    // from the local player's eyes, wherever it is, its look in the frame of its gravity (the
    // boots turn it to its wall), its plate over the frozen player
    to_the_player(&mut h);
    {
        let world = h.world_mut();
        let mut cameras = world.query::<(&GlobalTransform, &mut CameraController)>();
        let (transform, mut controller) = cameras.single_mut(world).unwrap();
        let way = controller.gravity.rotation().inverse() * (at - transform.translation());
        let flat = Vec2::new(way.x, way.z).length();
        controller.angle_x = (-way.x).atan2(-way.z);
        controller.angle_y = (-way.y).atan2(flat);
    }
    h.frames(4);
    h.snapshot("weightless_frozen_far");
    // the local player frozen: the frost over its screen
    h.wait_until("the local player frozen", Duration::from_secs(180), |w| {
        let mut frozen = w.try_query_filtered::<(), (With<Frozen>, With<CurrentPlayerMarker>)>();
        frozen.as_mut().is_some_and(|q| q.iter(w).next().is_some())
    });
    h.frames(6);
    h.snapshot("weightless_frozen_self");
}

/// The feet of the player as the client draws it.
fn feet_of(h: &mut Harness) -> Vec3 {
    centre(h) - Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0
}

/// The checkpoints of a lane of La Ligne Rouge east of `after`, along its middle row `z`, as the
/// client holds its blocks: each the feet of a runner on the middle of a gold or light blue pad.
fn redline_pads(h: &Harness, z: i32, after: f32) -> Vec<Vec3> {
    let (gold, pad) = (
        BlockId::from_name("gold_block").unwrap(),
        BlockId::from_name("light_blue_wool").unwrap(),
    );
    let map = h.world().resource::<ClientWorldMap>();
    let mut runs: Vec<(i32, i32, i32)> = Vec::new();
    for x in after.floor() as i32 + 1..after.floor() as i32 + 400 {
        for y in 32..128 {
            let here = map.blocks.get_block(IVec3::new(x, y, z)).map(|b| b.id);
            if here == Some(gold) || here == Some(pad) {
                match runs.last_mut() {
                    Some(run) if run.1 == x - 1 && run.2 == y => run.1 = x,
                    _ => runs.push((x, x, y)),
                }
            }
        }
    }
    runs.iter()
        .map(|&(x0, x1, y)| Vec3::new((x0 + x1 + 1) as f32 / 2.0, (y + 1) as f32, z as f32 + 0.5))
        .collect()
}

/// The teleports to send in the next frame, without typing them in the chat.
#[derive(Resource, Default)]
struct Teleports(Vec<Vec3>);

/// Sends the teleports asked, as lines of the chat: in a frame, while the client holds its
/// connection (between frames, the network pump does).
fn send_teleports(mut asked: ResMut<Teleports>, client: Option<ResMut<bevy_renet::RenetClient>>) {
    use crate::network::SendGameMessageExtension;
    let Some(mut client) = client else {
        return;
    };
    for to in asked.0.drain(..) {
        client.send_game_message(shared::messages::ClientToServerMessage::ChatMessage(
            shared::messages::ChatMessageRequest {
                content: format!("/tp {} {} {}", to.x, to.y, to.z),
            },
        ));
    }
}

/// Asks the server to teleport the player's feet to `to`, in the next frame.
fn send_tp(h: &mut Harness, to: Vec3) {
    h.world_mut().resource_mut::<Teleports>().0.push(to);
}

/// Teleports the player's feet to `to` and waits for the client to draw it there.
fn tp_to(h: &mut Harness, to: Vec3) {
    send_tp(h, to);
    h.wait_until("teleported", SERVER, |w| {
        let mut players = w.try_query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        players
            .as_mut()
            .and_then(|q| q.single(w).ok())
            .is_some_and(|at| at.translation.distance(to) < 2.5)
    });
}

/// Strikes down every target of the lane of middle row `z` the client draws, west to east: the
/// player held in each, which it runs into tick after tick, then back on `safe` before it falls
/// (a fall would stand the section's targets up again).
fn redline_strike(h: &mut Harness, z: i32, safe: Vec3) {
    let kind = MobKind::named("redline_target").expect("the targets' kind");
    let lane = move |w: &World| {
        let mut targets: Vec<Vec3> = mobs_of(w, kind)
            .into_iter()
            .filter(|at| (at.z - z as f32 - 0.5).abs() < 8.0)
            .collect();
        targets.sort_by(|a, b| a.x.total_cmp(&b.x));
        targets
    };
    let mut tries = (Vec3::ZERO, 0);
    while let Some(&target) = lane(h.world()).first() {
        tries = if tries.0.distance(target) < 0.5 {
            (target, tries.1 + 1)
        } else {
            (target, 1)
        };
        assert!(tries.1 < 8, "a target that does not go down at {target}");
        // its feet, the drawn mob being its body's centre: put there again each frame, so that
        // the body stays in it over a few ticks of the server
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2)
            && lane(h.world()).iter().any(|at| at.distance(target) < 0.5)
        {
            send_tp(h, target - Vec3::Y * 0.8);
            h.frames(1);
        }
        tp_to(h, safe);
    }
}

/// Alone on La Ligne Rouge (`games/redline/`, built by `just build-mods redline`): a run struck
/// to the finish, the player an operator put in each target (`/tp`) and on each checkpoint in
/// turn; the results with the medal, then Play again and the ghost of that run racing the
/// player in the next round. Saved with `UI_SNAPSHOTS=1`, as `redline_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::minigame_shots -- --ignored"]
fn snapshot_la_ligne_rouge_finished() {
    let addr = spawn_pack_server_with_ops("redline", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 8)")
        .with_servers(&[("Redline", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.app.init_resource::<Teleports>();
    h.app.add_systems(Update, send_teleports);
    h.wait_for(&L::lang("home.multiplayer"), STARTUP);
    h.click(&L::lang("home.multiplayer"));
    h.join_server_card("Redline");
    h.wait_for_game_state(GameState::Game, SERVER);
    h.wait_for(&L::lang("waiting_room.ready"), SERVER);
    h.frames(30);
    h.press(KeyCode::KeyG);
    h.wait_until("the race", Duration::from_secs(60), |w| {
        w.resource::<RoundHud>().0.is_some() && w.resource::<RoundIntro>().0.is_none()
    });
    settle(&mut h);
    let start = feet_of(&mut h);
    let z = start.z.floor() as i32;
    h.snapshot("redline_start");

    // section after section: its targets down, then its checkpoint, to the gold finish
    let mut at = start;
    loop {
        redline_strike(&mut h, z, at);
        h.frames(30);
        redline_strike(&mut h, z, at);
        let next = *redline_pads(&h, z, at.x + 1.0)
            .first()
            .expect("a checkpoint ahead");
        tp_to(&mut h, next);
        h.frames(20);
        at = next;
        if poll(&mut h, 3, |w| w.resource::<RoundResults>().0.is_some()) {
            break;
        }
        assert!(at.x < start.x + 600.0, "past the lane");
    }
    h.frames(10);
    h.snapshot("redline_finish");
    h.wait_for(
        &L::marker::<crate::ui::menus::round_results::RoundResultsRoot>(),
        SERVER,
    );
    h.frames(60);
    h.snapshot("redline_results");

    // Play again: the ghost of the run races the player from the start
    h.press(KeyCode::KeyG);
    h.wait_until("the next race", Duration::from_secs(60), |w| {
        w.resource::<RoundHud>().0.is_some() && w.resource::<RoundIntro>().0.is_none()
    });
    let ghost = |w: &World| {
        w.try_query_filtered::<&GlobalTransform, With<crate::player::ghost::Ghost>>()
            .and_then(|mut q| q.iter(w).next().map(|at| at.translation()))
    };
    if poll(&mut h, 10, |w| ghost(w).is_some()) {
        h.frames(30);
        let shown = ghost(h.world()).unwrap();
        glance(&mut h, shown + Vec3::new(-6.0, 3.0, 4.0), shown);
        h.snapshot("redline_ghost");
        to_the_player(&mut h);
    }
    h.frames(30);
    h.snapshot("redline_again");
}
