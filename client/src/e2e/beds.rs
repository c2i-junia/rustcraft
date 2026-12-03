//! A bed placed, slept in through the night and left in the morning, as a player sees it; and,
//! for a human (`UI_SNAPSHOTS=1`), pictures of beds turned the four ways and of the sleeper.

use bevy::input::mouse::MouseButton;
use bevy::prelude::*;
use shared::players::{Player, ViewMode};
use shared::world::decor::{bed_head_step, BED_HEAD};
use shared::world::{BlockData, BlockDirection, BlockId, ItemId};
use shared::DAY_DURATION_IN_TICKS;

use super::game::{enter_world, hold_click, is_block, place_ahead, slot};
use super::harness::{Harness, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::sleep::SleepVeil;
use crate::world::time::ClientTime;
use crate::world::ClientWorldMap;

fn local_player(w: &World) -> Player {
    w.try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap()
        .single(w)
        .unwrap()
        .clone()
}

/// How dark the veil of a sleeper is (`hud::sleep`).
fn darkness(w: &World) -> f32 {
    w.try_query_filtered::<&BackgroundColor, With<SleepVeil>>()
        .unwrap()
        .single(w)
        .unwrap()
        .0
        .alpha()
}

/// Draws beds turned the four ways in a row a few blocks ahead of `at`, by this client alone,
/// for the pictures.
fn four_beds(h: &mut Harness, at: IVec3) {
    let mut world = h.world_mut().resource_mut::<ClientWorldMap>();
    let colours = [
        BlockId::Bedroll,
        BlockId::BlueBedroll,
        BlockId::LimeBedroll,
        BlockId::YellowBedroll,
    ];
    let directions = [
        BlockDirection::Front,
        BlockDirection::Right,
        BlockDirection::Back,
        BlockDirection::Left,
    ];
    for (i, (id, direction)) in colours.into_iter().zip(directions).enumerate() {
        let foot = at + IVec3::new(-6 + 4 * i as i32, 0, -5);
        let head = foot + bed_head_step(direction);
        let block = BlockData::new(id, direction);
        world.blocks.set_block(foot, block);
        world.blocks.set_block(
            head,
            BlockData {
                level: BED_HEAD,
                ..block
            },
        );
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_player_sleeps_in_its_bed_through_the_night_and_gets_up_in_the_morning() {
    // At the start of the night, with no monster to keep the player awake
    let folder = GameFolder::new().with_peaceful_world("Beds").with_items(
        "Beds",
        "Tester",
        &[(0, ItemId::BlueBedroll, 1)],
    );
    let mut h = enter_world(folder, "Beds");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::BlueBedroll, 1))
    });

    // Placed, the bed takes the cell beyond the foot, away from the player, for its head
    let foot = place_ahead(&mut h);
    let world = h.world();
    let block = *world
        .resource::<ClientWorldMap>()
        .blocks
        .get_block(foot)
        .unwrap();
    let head = foot + bed_head_step(block.direction);
    h.wait_until("the head of the bed", SERVER, |w| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(head)
            .is_some_and(|half| half.level & BED_HEAD != 0 && half.id == BlockId::BlueBedroll)
    });
    assert!(is_block(h.world(), foot));

    let snapshots = std::env::var_os("UI_SNAPSHOTS").is_some_and(|value| value == "1");

    // A right click on it at night: the player lies down in it, its eyes on the pillow
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
    h.wait_until("asleep", SERVER, |w| local_player(w).sleeping.is_some());
    let rest = local_player(h.world()).sleeping.unwrap();
    assert_eq!((rest.foot, rest.head), (foot, head));
    if snapshots {
        // lying in the bed, as the others see it, before the screen is dark
        *h.world_mut().resource_mut::<ViewMode>() = ViewMode::ThirdPerson;
        camera_pitch(&mut h, 0.8);
        h.frames(2);
        h.snapshot("asleep_seen_from_behind");
        *h.world_mut().resource_mut::<ViewMode>() = ViewMode::FirstPerson;
        camera_pitch(&mut h, 0.0);
    }
    // the screen goes dark as it sleeps
    h.wait_until("the screen darkening", SERVER, |w| {
        let dark = darkness(w);
        dark > 0.3 && dark < 0.9
    });
    h.snapshot("falling_asleep");

    // The night passes once it slept: the morning, the player up beside the bed, the screen back
    h.wait_until("the morning", SERVER, |w| {
        local_player(w).sleeping.is_none()
            && w.resource::<ClientTime>().0 % DAY_DURATION_IN_TICKS >= DAY_DURATION_IN_TICKS / 2
    });
    let up = local_player(h.world()).position;
    assert!(
        up.floor().as_ivec3() != foot && up.floor().as_ivec3() != head,
        "out of the bed: {up}"
    );
    h.wait_until("the screen back", SERVER, |w| darkness(w) == 0.0);
    h.snapshot("morning");

    if snapshots {
        // By day, beds turned the four ways on a floor of stone above the grass, seen from above
        let floor = foot + IVec3::new(0, 6, -8);
        {
            let mut world = h.world_mut().resource_mut::<ClientWorldMap>();
            for x in -8..=8 {
                for z in -4..=4 {
                    let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
                    world.blocks.set_block(floor + IVec3::new(x, 0, z), stone);
                }
            }
        }
        four_beds(&mut h, floor + IVec3::new(0, 1, 5));
        let world = h.world_mut();
        let camera = world
            .query_filtered::<Entity, With<CameraController>>()
            .single(world)
            .unwrap();
        world.entity_mut(camera).remove::<CameraController>();
        let eye = floor.as_vec3() + Vec3::new(0.5, 6.0, 7.0);
        *world.get_mut::<Transform>(camera).unwrap() = Transform::from_translation(eye)
            .looking_at(floor.as_vec3() + Vec3::new(0.5, 1.0, 0.5), Vec3::Y);
        h.frames(30);
        h.snapshot("beds_four_ways");
    }
}

/// Turns the camera `pitch` down.
fn camera_pitch(h: &mut Harness, pitch: f32) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    world.get_mut::<CameraController>(camera).unwrap().angle_y = pitch;
    h.frames(2);
}
