//! Pictures of Le Brasier, the hub of the official network (the `lobby` pack), for a human to
//! look at.

use std::time::Instant;

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::seed::GameFolder;
use super::shaders::looking;
use super::waiting_room::spawn_pack_server;
use crate::camera::{underwater_fog_system, CameraController};
use crate::player::PlayerBody;
use crate::state::GameState;
use crate::world::ClientWorldMap;

/// The hub from the spawn, from above, along a pier, at the frame of an islet, under the cliffs
/// of La Voie du Vertige, on the side of Givre, from under the islands and at the forge, at the
/// blue hour the lobby holds. Saved with `UI_SNAPSHOTS=1`, as `hub_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client --release e2e::hub -- --ignored"]
fn snapshot_the_hub() {
    let addr = spawn_pack_server("lobby");
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 12)")
        .with_servers(&[("Lobby", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Lobby");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));
    h.wait_for(&L::text("Games (/play <game>):"), SERVER);
    h.snapshot("hub_arrival");

    // Drawn once the chunks held did not change for three seconds
    let mut last = (usize::MAX, Instant::now());
    while last.1.elapsed().as_secs_f64() < 3. {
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
    h.frames(60);
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    world.entity_mut(camera).remove::<CameraController>();
    let mut nodes = world.query_filtered::<&mut Node, Without<ChildOf>>();
    for mut node in nodes.iter_mut(world) {
        node.display = Display::None;
    }
    let mut bodies = world.query_filtered::<&mut Visibility, With<PlayerBody>>();
    for mut body in bodies.iter_mut(world) {
        *body = Visibility::Hidden;
    }
    h.hide_the_view_model();

    for (name, from, to) in [
        (
            "hub_spawn",
            Vec3::new(0.5, 66.6, 10.5),
            Vec3::new(0.5, 70., -10.),
        ),
        (
            "hub_above",
            Vec3::new(48., 104., 70.),
            Vec3::new(0., 58., 0.),
        ),
        (
            "hub_pier",
            Vec3::new(-14., 66.8, -23.),
            Vec3::new(-31., 68., -54.),
        ),
        (
            "hub_islet",
            Vec3::new(-48., 67., -30.5),
            Vec3::new(-60., 67.5, -30.5),
        ),
        (
            "hub_voie",
            Vec3::new(-25., 69., 16.),
            Vec3::new(-33., 57., -2.),
        ),
        (
            "hub_givre",
            Vec3::new(14., 72., 30.),
            Vec3::new(31., 66., 57.),
        ),
        (
            "hub_below",
            Vec3::new(10., 44., 78.),
            Vec3::new(0., 58., 0.),
        ),
        ("hub_forge", Vec3::new(9., 68., 9.), Vec3::new(0., 70., 0.)),
    ] {
        let world = h.world_mut();
        *world.get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(from).with_rotation(looking(from, to));
        world.entity_mut(camera).insert(CameraController::default());
        world.run_system_once(underwater_fog_system).unwrap();
        world.entity_mut(camera).remove::<CameraController>();
        // the chunks newly in view are meshed
        h.frames(90);
        h.snapshot(name);
    }
}

/// The Workshop of the hub: its screen and its mannequin trying a trail, an aura and feathers,
/// then the player wearing a trail, an aura and a title, seen from the front as it walks. The
/// lobby runs off the network here: the Workshop and what the player wears are given to the
/// client as the server would send them. Saved with `UI_SNAPSHOTS=1`, as `workshop_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client --release e2e::hub -- --ignored"]
fn snapshot_the_workshop() {
    use shared::messages::{LooksView, WorkshopScreenView};
    use shared::players::{Player, ViewMode};

    use crate::player::cosmetics::PlayerLooks;
    use crate::player::CurrentPlayerMarker;
    use crate::ui::menus::workshop::Workshop;

    let addr = spawn_pack_server("lobby");
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 6)")
        .with_servers(&[("Lobby", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Lobby");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));
    h.wait_for(&L::text("Games (/play <game>):"), SERVER);
    h.frames(120);

    let looks = LooksView {
        trail: Some("trail_frost".into()),
        title: Some("title_spark".into()),
        ..default()
    };
    h.world_mut()
        .insert_resource(Workshop(Some(WorkshopScreenView {
            shards: 245,
            owned: vec![
                "trail_frost".into(),
                "trail_ash".into(),
                "title_spark".into(),
            ],
            looks: looks.clone(),
            refused: None,
        })));
    h.wait_for(&L::text("Embers"), SERVER);
    for (tab, card, name) in [
        (None, "Embers", "workshop_trail"),
        (Some("Auras"), "Hearth", "workshop_aura"),
        (Some("Feathers"), "Gold Feathers", "workshop_feather"),
    ] {
        if let Some(tab) = tab {
            h.click(&L::text(tab));
            h.wait_for(&L::text(card), SERVER);
        }
        h.click(&L::text(card));
        h.frames(90);
        h.snapshot(name);
    }
    h.press(KeyCode::Escape);
    h.frames(10);
    // Escape closes the Workshop, and only it
    assert!(!h.is_visible(&L::marker::<crate::ui::menus::workshop::WorkshopRoot>()));
    assert!(!h.is_visible(&L::marker::<crate::ui::menus::pause::PauseMenu>()));

    // the player wears the embers, the hearth and its title, seen from the front as it walks
    let world = h.world_mut();
    let id = world
        .query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap()
        .id;
    world.insert_resource(PlayerLooks(
        [(
            id,
            LooksView {
                trail: Some("trail_embers".into()),
                aura: Some("aura_hearth".into()),
                ..looks
            },
        )]
        .into(),
    ));
    world.insert_resource(ViewMode::ThirdPersonFront);
    h.key_down(KeyCode::KeyS);
    h.frames(45);
    h.key_up(KeyCode::KeyS);
    h.frames(5);
    h.snapshot("workshop_worn");
}

/// The Hall of Records of the hub: the statues of the record holders on their plinths and the
/// crowned at the end of the aisle, seen from its entrance, then the Carnet des rivalités its
/// Archivist opens; then the cards of the whim and of the featured mode of the season, the
/// season's track in the profile and a round's results that climb it. The lobby runs off the network here: the statues and the profile are given
/// to the client as the server would send them. Saved with `UI_SNAPSHOTS=1`, as `hall_*`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test -p client --release e2e::hub -- --ignored"]
fn snapshot_the_hall() {
    use std::f32::consts::{FRAC_PI_2, PI};

    use shared::messages::{FigureHolds, FigureView, ProfileView, RecordView};
    use shared::players::skin::PlayerSkin;

    use crate::player::figures::Figures;
    use crate::ui::menus::profile::Profile;

    // an operator, who moves itself to the Hall
    let addr = super::waiting_room::spawn_pack_server_with_ops("lobby", &["Tester"]);
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 6)")
        .with_servers(&[("Lobby", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Lobby");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));
    h.wait_for(&L::text("Games (/play <game>):"), SERVER);

    // at the entrance of the Hall (centre -13, -11), looking down its aisle to the west
    h.command("/tp -5.5 65 -10.5");
    h.frames(120);
    let world = h.world_mut();
    let mut cameras = world.query::<&mut CameraController>();
    let mut camera = cameras.single_mut(world).unwrap();
    camera.angle_x = FRAC_PI_2;
    camera.angle_y = -0.08;

    // the plinths of the lobby (`common::hall_plinths`): two rows of six records, the crowned
    let holders: [(&str, &str, &str, RecordView); 12] = [
        ("Miner", "Camille", "floor", RecordView::Score(48)),
        ("Sailor", "Audran", "course", RecordView::Time(61_300)),
        ("Ranger", "Bea", "arena", RecordView::Wins(12)),
        ("Scholar", "Camille", "replica", RecordView::Score(9)),
        ("Smith", "Audran", "wall", RecordView::Score(31)),
        ("Miner", "Eli", "firebrand", RecordView::Wins(7)),
        ("Healer", "Bea", "front", RecordView::Score(64)),
        ("Guard", "Dani", "pass", RecordView::Score(5)),
        ("Sailor", "Eli", "rail", RecordView::Time(47_800)),
        ("Ranger", "Dani", "trapline", RecordView::Time(88_400)),
        ("Scholar", "Bea", "descent", RecordView::Score(42)),
        ("Smith", "Camille", "hearths", RecordView::Wins(9)),
    ];
    let mut figures: Vec<_> = holders
        .into_iter()
        .enumerate()
        .map(|(i, (skin, name, game, record))| {
            // the back row looks south, the front row north
            let (z, yaw) = if i < 6 { (-12.5, PI) } else { (-8.5, 0.0) };
            FigureView {
                at: Vec3::new(-17.5 + 2.0 * (i % 6) as f32, 66.0, z),
                yaw,
                skin: PlayerSkin::BuiltIn(skin.into()),
                name: name.into(),
                holds: FigureHolds::Record {
                    game: game.into(),
                    record,
                },
            }
        })
        .collect();
    figures.push(FigureView {
        at: Vec3::new(-17.5, 66.0, -10.5),
        yaw: 3.0 * FRAC_PI_2,
        skin: PlayerSkin::BuiltIn("Gardener".into()),
        name: "Audran".into(),
        holds: FigureHolds::Crown,
    });
    h.world_mut().insert_resource(Figures(figures));
    h.frames(120);
    h.snapshot("hall_statues");

    // in the aisle, before the record of The Cage: the statue looked at says who it is
    h.command("/tp -13.5 65 -10.2");
    h.frames(60);
    let world = h.world_mut();
    let mut cameras = world.query::<&mut CameraController>();
    let mut camera = cameras.single_mut(world).unwrap();
    camera.angle_x = 0.0;
    camera.angle_y = -0.3;
    h.frames(30);
    h.snapshot("hall_record");

    // the Archivist opens the profile on its Carnet des rivalités
    h.world_mut().insert_resource(Profile(Some(ProfileView {
        open_rivals: true,
        ..crate::ui::menus::profile::tests::profile()
    })));
    h.wait_for(&L::text("Bête noire · 3 lost in a row"), SERVER);
    h.frames(30);
    h.snapshot("hall_rivals");
    h.press(KeyCode::Escape);
    h.frames(10);

    // the card of a mode the whim of the week plays in, as its host shows it, by the board of
    // the Foyer (a lobby off the network has no whim: the card is the one it would send)
    h.command("/tp 8.5 65 5.5");
    h.frames(60);
    let world = h.world_mut();
    let mut cameras = world.query::<&mut CameraController>();
    let mut camera = cameras.single_mut(world).unwrap();
    camera.angle_x = FRAC_PI_2;
    camera.angle_y = 0.05;
    let rule = |icon: &str, text: &str| shared::messages::IntroRuleView {
        icon: icon.into(),
        text: text.into(),
    };
    h.world_mut()
        .insert_resource(crate::ui::hud::round_intro::RoundIntro(Some(
            shared::messages::RoundIntroView {
                title: "floor.name".into(),
                goal: "floor.intro.goal".into(),
                rules: vec![
                    rule("snow", "floor.intro.crumble"),
                    rule("orange_wool", "lobby.card.floor.two"),
                    rule("light_blue_wool", "lobby.card.floor.six"),
                    rule("leather_boots", "whim.leap.rule"),
                ],
                countdown: None,
            },
        )));
    h.wait_for(&L::text("Whim of the week: everyone jumps higher"), SERVER);
    h.frames(30);
    h.snapshot("whim_card");

    // the card of the featured mode of the season, with the whim: its rounds give double
    // experience
    h.world_mut()
        .insert_resource(crate::ui::hud::round_intro::RoundIntro(Some(
            shared::messages::RoundIntroView {
                title: "arena.name".into(),
                goal: "arena.intro.goal".into(),
                rules: vec![
                    rule("iron_sword", "arena.intro.knock"),
                    rule("orange_wool", "lobby.card.arena.two"),
                    rule("light_blue_wool", "lobby.card.arena.six"),
                    rule("leather_boots", "whim.leap.rule"),
                    rule("gold_ingot", "lobby.card.featured"),
                ],
                countdown: None,
            },
        )));
    h.wait_for(&L::text("On the poster: double experience"), SERVER);
    h.frames(30);
    h.snapshot("season_card");
    h.world_mut()
        .insert_resource(crate::ui::hud::round_intro::RoundIntro(None));

    // the track of the season, a tab of the profile
    h.world_mut()
        .insert_resource(Profile(Some(crate::ui::menus::profile::tests::profile())));
    h.wait_for(&L::text("Season"), SERVER);
    h.click(&L::text("Season"));
    h.wait_for(&L::text("Tier 12 / 30"), SERVER);
    h.frames(30);
    h.snapshot("season_track");
    h.press(KeyCode::Escape);
    h.frames(10);

    // the results of a round of the featured mode: its experience doubled, the tier of the track
    h.world_mut()
        .insert_resource(crate::ui::menus::round_results::RoundResults(Some(
            crate::ui::menus::round_results::tests::with_season(),
        )));
    h.wait_for(&L::text("Season 1 · Tier 5 / 30"), SERVER);
    h.frames(30);
    h.snapshot("season_results");
}
