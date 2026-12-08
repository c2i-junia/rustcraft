//! The name plates over the other players: none over the local player, all of a plate near,
//! the name alone farther, a diamond far, faded behind a block, each centred over its head, in
//! third person and in first person alike.

use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::window::PrimaryWindow;
use shared::messages::{LooksView, PlayerSave, PlayerSpawnEvent};
use shared::players::game_mode::GameMode;
use shared::players::{Player, ViewMode, PLAYER_HEIGHT};
use shared::world::{BlockData, BlockDirection, BlockId};

use super::game::enter_world;
use super::harness::SCREEN;
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::player::cosmetics::PlayerLooks;
use crate::player::{
    CurrentPlayerMarker, PlateLook, PlayerLabel, PlayerTeams, Side, Tier, AIMED_LIFT,
};
use crate::ui::menus::profile::PlayerLevels;
use crate::world::rendering::render_scale::to_window;
use crate::world::ClientWorldMap;

fn local_player(w: &World) -> Player {
    w.try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap()
        .single(w)
        .unwrap()
        .clone()
}

/// The plate over the player `id`: its root, and its look.
fn plate_of(w: &World, id: u64) -> Option<(Entity, PlateLook, Visibility)> {
    let body = w
        .try_query::<(Entity, &Player)>()?
        .iter(w)
        .find(|(_, player)| player.id == id)?
        .0;
    w.try_query::<(Entity, &PlayerLabel, &PlateLook, &Visibility)>()?
        .iter(w)
        .find(|(_, label, ..)| label.entity == body)
        .map(|(plate, _, look, shown)| (plate, *look, *shown))
}

/// Where the tip of the plate of the player `id` should be, in physical pixels of the window.
fn tip_on_screen(w: &mut World, id: u64) -> Vec2 {
    let at = w
        .query::<&Player>()
        .iter(w)
        .find(|player| player.id == id)
        .unwrap()
        .position;
    let (camera, eye) = w
        .query_filtered::<(&Camera, &GlobalTransform), With<CameraController>>()
        .single(w)
        .unwrap();
    let tip = at + Vec3::Y * (PLAYER_HEIGHT / 2.0 + 0.35);
    let viewport = camera.logical_viewport_size().unwrap();
    let on_viewport = camera.world_to_viewport(eye, tip).unwrap();
    let window = w
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .single(w)
        .unwrap();
    let size = Vec2::new(window.width(), window.height());
    to_window(on_viewport, viewport, size) * window.scale_factor()
}

/// Each plate of `ids` is centred over its head, the tip of its tick just above it, in the frame
/// drawn.
fn assert_centred(w: &mut World, ids: &[u64]) {
    for &id in ids {
        let (plate, look, _) = plate_of(w, id).unwrap();
        let node = *w.get::<ComputedNode>(plate).unwrap();
        let centre = w.get::<UiGlobalTransform>(plate).unwrap().translation;
        let lift = if look.aimed { AIMED_LIFT } else { 0.0 } * node.inverse_scale_factor().recip();
        let bottom = centre.y + node.size().y / 2.0 + lift;
        let tip = tip_on_screen(w, id);
        assert!(
            (centre.x - tip.x).abs() <= 2.0 && (bottom - tip.y).abs() <= 2.0,
            "the plate of {id} at {centre} (bottom {bottom}), its tip at {tip}"
        );
    }
}

const NEAR: u64 = 9001;
const MID: u64 = 9002;
const FAR: u64 = 9003;
const BEHIND: u64 = 9004;

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_other_players_wear_plates_that_say_less_the_farther_they_are() {
    // high in the open sky, so that only the block put there stands in the way
    let folder = GameFolder::new()
        .with_world("Plates")
        .with_player("Plates", "Tester", |player| {
            player.position = Vec3::new(0.5, 150.0, 0.5);
            player.game_mode = GameMode::Creative;
            player.is_flying = true;
        });
    let mut h = enter_world(folder, "Plates");
    h.hide_the_view_model();
    *h.world_mut().resource_mut::<ViewMode>() = ViewMode::ThirdPerson;
    let world = h.world_mut();
    let mut cameras = world.query::<&mut CameraController>();
    let mut camera = cameras.single_mut(world).unwrap();
    camera.angle_x = 0.0;
    camera.angle_y = 0.0;
    h.frames(5);

    // Four players ahead: near, in the middle, far, and one behind a block
    let me = local_player(h.world());
    let world = h.world_mut();
    let eye = *world
        .query_filtered::<&GlobalTransform, With<CameraController>>()
        .single(world)
        .unwrap();
    let ahead = eye.forward().with_y(0.0).normalize();
    let right = eye.right().with_y(0.0).normalize();
    let others = [
        (NEAR, "Lyra", ahead * 6.0 - right * 1.5),
        (MID, "Spirit", ahead * 24.0 + right * 3.0),
        (FAR, "Okto", ahead * 52.0 - right * 8.0),
        (BEHIND, "Mabel", ahead * 9.0 + right * 3.5),
    ];
    for (id, name, offset) in others {
        world.write_message(PlayerSpawnEvent {
            id,
            name: name.into(),
            data: PlayerSave {
                position: me.position + offset,
                ..default()
            },
            skin: default(),
        });
    }
    // The near one and the one in the middle are of the official network: a level and a title
    world.insert_resource(PlayerLevels([(NEAR, 12), (MID, 7)].into_iter().collect()));
    let titled = LooksView {
        title: Some("title_spark".into()),
        ..default()
    };
    world.insert_resource(PlayerLooks(
        [(NEAR, titled.clone()), (MID, titled)]
            .into_iter()
            .collect(),
    ));
    // a wall of 3 by 3 two blocks before the hidden one, across its line of sight
    let wall = me.position + ahead * 7.0 + right * 3.5;
    let mut map = world.resource_mut::<ClientWorldMap>();
    for across in -1..=1 {
        for up in -1..=1 {
            let cell = (wall + right * across as f32 + Vec3::Y * up as f32).floor();
            let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
            map.blocks.set_block(cell.as_ivec3(), stone);
        }
    }
    let middle = wall.floor().as_ivec3();
    assert!(
        map.blocks.get_block(middle).is_some(),
        "the wall stands in a loaded chunk"
    );

    h.wait_until("the four plates placed", SCREEN, |w| {
        [NEAR, MID, FAR, BEHIND]
            .into_iter()
            .all(|id| plate_of(w, id).is_some_and(|(_, _, shown)| shown == Visibility::Visible))
    });
    h.frames(5);
    h.snapshot("plates_third_person");

    // The local player has none: in third person it sat on the reticle
    let w = h.world_mut();
    let mine = w
        .query_filtered::<Entity, With<CurrentPlayerMarker>>()
        .single(w)
        .unwrap();
    assert!(
        !w.query::<&PlayerLabel>()
            .iter(w)
            .any(|label| label.entity == mine),
        "a plate over the local player"
    );

    // Each shows less the farther it is, and the one behind the wall fades
    let look = |w: &World, id| plate_of(w, id).unwrap().1;
    assert_eq!(look(w, NEAR).tier, Tier::Near);
    assert!(!look(w, NEAR).faded);
    assert_eq!(look(w, MID).tier, Tier::Mid);
    assert_eq!(look(w, FAR).tier, Tier::Far);
    let behind = look(w, BEHIND);
    assert!(behind.faded, "the plate behind the wall: {behind:?}");

    // Each is centred over the head, the tip of its tick just above it
    assert_centred(w, &[NEAR, MID, FAR]);

    // and stays there as the camera turns: in the frame drawn, not one frame late
    for turn in [0.04, -0.08, 0.04] {
        let mut cameras = h.world_mut().query::<&mut CameraController>();
        cameras.single_mut(h.world_mut()).unwrap().angle_x += turn;
        h.frames(1);
        assert_centred(h.world_mut(), &[NEAR, MID, FAR]);
    }
    let w = h.world_mut();

    // The near one says its level and its title, the one in the middle its level alone
    let texts_of = |w: &mut World, plate: Entity| {
        let mut shown = Vec::new();
        let mut stack = vec![plate];
        while let Some(entity) = stack.pop() {
            if w.get::<Node>(entity)
                .is_some_and(|node| node.display == Display::None)
            {
                continue;
            }
            if let Some(text) = w.get::<Text>(entity) {
                shown.push(text.0.clone());
            }
            if let Some(children) = w.get::<Children>(entity) {
                stack.extend(children.iter());
            }
        }
        shown.sort();
        shown
    };
    let near = plate_of(w, NEAR).unwrap().0;
    let mid = plate_of(w, MID).unwrap().0;
    assert_eq!(texts_of(w, near), ["Lyra", "Spark", "♦12"]);
    assert_eq!(texts_of(w, mid), ["Spirit", "♦7"]);

    // A friend of the account wears its name in green after a pip, whatever the case of its name,
    // where the server checks names against accounts: a realm, say
    use rustcraft_protocol::friends::{Friend, FriendsView, Presence};
    w.insert_resource(crate::network::session::SessionOrigin::Server {
        name: "A realm".into(),
        ip: "127.0.0.1:8000".into(),
        address: std::net::SocketAddr::from(([127, 0, 0, 1], 8000)),
        realm: Some(uuid::Uuid::nil()),
        network: None,
    });
    w.resource_mut::<crate::friends::Friends>()
        .show_for_test(FriendsView {
            friends: vec![Friend {
                account: uuid::Uuid::from_u128(1),
                name: "spirit".into(),
                presence: Presence::Solo,
                joinable: false,
                level: None,
                friends_for_secs: 0,
            }],
            ..default()
        });
    h.frames(5);
    let w = h.world_mut();
    let friends: Vec<u64> = [NEAR, MID, FAR, BEHIND]
        .into_iter()
        .filter(|&id| {
            let plate = plate_of(w, id).unwrap().0;
            w.get::<crate::player::FriendPlate>(plate).is_some()
        })
        .collect();
    assert_eq!(friends, [MID]);
    h.snapshot("plates_friend");
    let w = h.world_mut();

    // In a match, a player of the other team behind a block has no plate, and each wears its
    // side's colour
    let me = local_player(w).id;
    w.insert_resource(PlayerTeams(
        [(me, "blue"), (NEAR, "blue"), (MID, "red"), (BEHIND, "red")]
            .into_iter()
            .map(|(id, team)| (id, team.to_string()))
            .collect(),
    ));
    h.frames(5);
    h.snapshot("plates_teams");
    let w = h.world_mut();
    assert_eq!(look(w, NEAR).side, Side::Ally);
    assert_eq!(
        (look(w, MID).tier, look(w, MID).side),
        (Tier::Mid, Side::Enemy)
    );
    assert_eq!(look(w, FAR).side, Side::None);
    assert_eq!(plate_of(w, BEHIND).unwrap().2, Visibility::Hidden);

    // In first person, the others' plates show all the same
    *h.world_mut().resource_mut::<ViewMode>() = ViewMode::FirstPerson;
    h.frames(10);
    let w = h.world_mut();
    assert_eq!(plate_of(w, NEAR).unwrap().2, Visibility::Visible);
    h.snapshot("plates_first_person");
}
