//! Pictures of Space, wave 3 (`docs/rfcs/space-living.md`), for a human to look at: the Sparrow
//! landed on the ground and coming down under its parachutes, a player in the space suit and the
//! Sparrow in the Void over the globe, the HUD's bottle gauge, and a room of glass and regolith
//! on the Pâle with its air generator lit. Seed 42 with the pack `space`, one at a time (three
//! clients at once on lavapipe can miss a picture):
//! `UI_SNAPSHOTS=1 cargo test -p client --lib e2e::space_living -- --ignored --test-threads=1`.

use bevy::prelude::*;
use shared::players::air::MAX_BOTTLE;
use shared::players::armour::ArmourPiece;
use shared::players::game_mode::GameMode;
use shared::players::inventory::FURNACE_FUEL_SLOT;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::vehicles::VehicleId;
use shared::world::{BlockId, ItemId, ItemStack};

use super::harness::{Harness, SERVER};
use super::locator::Locator as L;
use super::mobs::{look_at, right_click};
use super::places::{enter_as, settle, settle_frames, shoot};
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::bottle::BottleGauge;
use crate::vehicles::VehicleMeshes;
use crate::world::ClientWorldMap;

const SEED: u32 = 42;
const RENDER: u32 = 12;
/// The centre column of the Pâle of seed 42 (`common::Pale::new(42).centre`), and a height
/// over its top face.
const PALE_TOP: Vec3 = Vec3::new(258.5, 4396.0, -756.5);

fn packs() -> Vec<String> {
    vec!["space".to_string()]
}

fn local_player(w: &World) -> Player {
    w.try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap()
        .single(w)
        .unwrap()
        .clone()
}

fn feet(w: &World) -> Vec3 {
    local_player(w).position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

/// The vehicles drawn on the client.
fn drawn(w: &World) -> Vec<VehicleId> {
    let meshes = w.resource::<VehicleMeshes>();
    let world = w.resource::<ClientWorldMap>();
    world
        .blocks
        .vehicles()
        .iter()
        .map(|(id, _)| id)
        .filter(|id| meshes.root(*id).is_some())
        .collect()
}

/// Launches a Sparrow in front of the player and waits for it to be drawn.
fn launch_sparrow(h: &mut Harness) -> VehicleId {
    let before = drawn(h.world());
    h.command("/vehicle spawn sparrow");
    h.wait_until("the Sparrow drawn", SERVER, |w| {
        drawn(w).len() > before.len()
    });
    let id = drawn(h.world())
        .into_iter()
        .find(|id| !before.contains(id))
        .unwrap();
    // its meshes made and its parts placed
    h.frames(20);
    id
}

/// The middle of the box of the vehicle `id`, its velocity, whether its parachutes are open and
/// whether its gear holds it.
fn sparrow(w: &World, id: VehicleId) -> (Vec3, Vec3, bool, bool) {
    let world = w.resource::<ClientWorldMap>();
    let vehicle = world.blocks.vehicles().get(id).expect("the Sparrow");
    let (lo, hi) = vehicle.world_box().expect("its blocks");
    (
        (lo + hi) / 2.0,
        vehicle.velocity,
        vehicle.chute_open,
        vehicle.gear_held,
    )
}

/// Gives the camera back to the player, after `shoot` took it away.
fn camera_back_to_the_player(h: &mut Harness) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<Camera3d>>()
        .iter(world)
        .next()
        .unwrap();
    world.entity_mut(camera).insert(CameraController::default());
}

/// Runs frames until `condition` holds, or 60 seconds went by.
fn until(h: &mut Harness, condition: impl Fn(&World) -> bool) -> bool {
    let start = web_time::Instant::now();
    while start.elapsed().as_secs() < 60 {
        if condition(h.world()) {
            return true;
        }
        h.frames(1);
    }
    false
}

/// Not a check: a Sparrow launched on the ground by the spawn, landed on its gear; then a second
/// one let go 70 blocks up, coming down under its parachutes, and landed after.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::space_living -- --ignored"]
fn the_sparrow_on_the_ground_and_under_its_parachutes() {
    let mut h = enter_as("SparrowGround", SEED, &packs(), RENDER, None, |player| {
        player.game_mode = GameMode::Creative;
        player.is_flying = false;
    });
    settle(&mut h);
    h.wait_until("the player on the ground", SERVER, |w| {
        local_player(w).on_ground
    });
    let landed = launch_sparrow(&mut h);
    let held = until(&mut h, |w| sparrow(w, landed).3);
    eprintln!("the Sparrow on the ground: gear held {held}");
    settle_frames(&mut h, 3.0);
    let (centre, ..) = sparrow(h.world(), landed);
    let bottom = centre - Vec3::Y * 1.5;
    shoot(
        &mut h,
        "sparrow_ground",
        centre + Vec3::new(6.0, 0.5, 5.0),
        bottom,
        Vec3::Y,
    );
    shoot(
        &mut h,
        "sparrow_ground_low",
        centre + Vec3::new(-4.5, -1.2, 4.0),
        centre - Vec3::Y * 0.5,
        Vec3::Y,
    );

    // Another, 70 blocks up and 24 aside: it falls, and its parachutes open in the air
    camera_back_to_the_player(&mut h);
    // launched at once from where the player is put, before it falls far
    h.command("/tp ~24 ~70 ~");
    h.wait_until("up there", SERVER, |w| feet(w).y > bottom.y + 50.0);
    let falling = launch_sparrow(&mut h);
    let open = until(&mut h, |w| {
        let (_, velocity, open, _) = sparrow(w, falling);
        open && velocity.y < -1.0
    });
    eprintln!("the parachutes open: {open}");
    settle_frames(&mut h, 1.5);
    let (centre, velocity, open, _) = sparrow(h.world(), falling);
    eprintln!("falling at {velocity}, parachutes open {open}");
    // from farther off and aimed under it: it falls on while the picture is taken
    shoot(
        &mut h,
        "sparrow_parachutes",
        centre + Vec3::new(14.0, -4.0, 12.0),
        centre - Vec3::Y * 2.0,
        Vec3::Y,
    );
    let (centre, ..) = sparrow(h.world(), falling);
    shoot(
        &mut h,
        "sparrow_landed_after_parachutes",
        centre + Vec3::new(22.0, 2.0, 4.0),
        centre - Vec3::Y * 4.0,
        Vec3::Y,
    );
}

/// Not a check: a survival player in the four pieces of the space suit, its bottle partly used,
/// 1 700 blocks up in the Void over the spawn, a Sparrow launched beside it: the gauge over the
/// hotbar, the suit on the model in third person, the Sparrow with the globe below.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::space_living -- --ignored"]
fn a_suited_player_and_the_sparrow_in_the_void() {
    let mut h = enter_as("SuitVoid", SEED, &packs(), RENDER, None, |player| {
        player.position = Vec3::new(0.5, 1700.0, 0.5);
        player.game_mode = GameMode::Survival;
        player.is_flying = false;
        player.bottle = MAX_BOTTLE * 55 / 100;
        let suit = [
            ItemId::SpaceHelmet,
            ItemId::SpaceSuit,
            ItemId::SpaceTrousers,
            ItemId::SpaceBoots,
        ];
        for (piece, item_id) in ArmourPiece::ALL.into_iter().zip(suit) {
            player.inventory.inner.insert(
                piece.slot(),
                ItemStack {
                    item_id,
                    item_type: item_id.get_default_type(),
                    nb: 1,
                },
            );
        }
    });
    settle(&mut h);
    h.wait_for(&L::marker::<BottleGauge>(), SERVER);
    let sparrow_id = launch_sparrow(&mut h);
    // looking down ahead, at the Sparrow and the globe
    let (centre, ..) = sparrow(h.world(), sparrow_id);
    look_at(&mut h, centre - Vec3::Y * 2.0);
    h.frames(30);
    h.snapshot("void_hud");

    h.press(KeyCode::F5);
    h.frames(30);
    h.snapshot("void_third_person");
    let at = local_player(h.world()).position;
    shoot(
        &mut h,
        "suit_front",
        at + Vec3::new(1.5, 0.6, -2.4),
        at,
        Vec3::Y,
    );
    shoot(
        &mut h,
        "suit_back",
        at + Vec3::new(-1.5, 0.9, 2.4),
        at,
        Vec3::Y,
    );
    let (centre, ..) = sparrow(h.world(), sparrow_id);
    shoot(
        &mut h,
        "sparrow_void",
        centre + Vec3::new(7.0, 5.0, 8.0),
        centre - Vec3::Y * 3.0,
        Vec3::Y,
    );
    shoot(
        &mut h,
        "sparrow_void_globe",
        centre + Vec3::new(4.0, 7.0, 4.0),
        centre - Vec3::new(4.0, 12.0, 4.0),
        Vec3::Y,
    );
}

/// Not a check: on the Pâle's top face, a room of regolith and glass built around the player, an
/// air generator in it given ice through its screen as a player does, then seen lit from out of
/// the room.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::space_living -- --ignored"]
fn a_lit_air_generator_in_a_room_on_the_pale() {
    let mut h = enter_as("PaleRoom", SEED, &packs(), RENDER, None, |player| {
        player.position = PALE_TOP;
        player.game_mode = GameMode::Creative;
        player.is_flying = false;
        for (slot, item_id, nb) in [(0, ItemId::AirGenerator, 1), (9, ItemId::Ice, 16)] {
            player.inventory.inner.insert(
                slot,
                ItemStack {
                    item_id,
                    item_type: item_id.get_default_type(),
                    nb,
                },
            );
        }
    });
    settle(&mut h);
    h.wait_until("the player on the Pâle", SERVER, |w| {
        local_player(w).on_ground
    });
    let at = feet(h.world()).floor().as_ivec3();
    let floor = at.y - 1;
    let (x0, z0) = (at.x - 3, at.z - 3);
    let (x1, z1) = (x0 + 6, z0 + 6);
    let fill = |h: &mut Harness, y0: i32, y1: i32, block: &str, how: &str| {
        h.command(&format!(
            "/fill {x0} {y0} {z0} {x1} {y1} {z1} {block} {how} cuboid"
        ));
    };
    fill(&mut h, floor, floor, "space_regolith", "solid");
    fill(&mut h, floor + 1, floor + 3, "air", "solid");
    fill(&mut h, floor + 1, floor + 3, "glass", "walls");
    fill(&mut h, floor + 4, floor + 4, "space_regolith", "solid");
    settle_frames(&mut h, 2.0);
    // Placed by hand on the floor, facing the player: `/fill` would put the block without the
    // furnace that holds its fuel
    let generator = IVec3::new(at.x, floor + 1, z0 + 1);
    look_at(
        &mut h,
        Vec3::new(
            generator.x as f32 + 0.5,
            floor as f32 + 1.0,
            generator.z as f32 + 0.5,
        ),
    );
    h.frames(10);
    right_click(&mut h);
    let placed = |w: &World| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(generator)
            .is_some_and(|block| block.id == BlockId::AirGenerator)
    };
    h.wait_until("the generator placed", SERVER, placed);
    settle_frames(&mut h, 2.0);

    // Its fuel put in by hand: the ice picked up from the inventory, dropped in the fuel slot
    look_at(&mut h, generator.as_vec3() + Vec3::splat(0.5));
    h.frames(10);
    right_click(&mut h);
    h.wait_for(&L::cell(FURNACE_FUEL_SLOT), SERVER);
    h.click(&L::cell(9));
    h.click(&L::cell(FURNACE_FUEL_SLOT));
    let lit = |w: &World| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(generator)
            .is_some_and(|block| block.id == BlockId::LitAirGenerator)
    };
    let was_lit = until(&mut h, lit);
    eprintln!("the generator lit: {was_lit}");
    // seen from out of the room, lit before and after each picture: a picture can take longer
    // than the 20 s an ice burns on a loaded machine; the room full, the generator goes out, and
    // a pane taken out and put back (a leak, then a room to fill again) lights it once more
    h.press(KeyCode::Escape);
    h.frames(3);
    let room = Vec3::new(x0 as f32 + 3.5, floor as f32 + 2.5, z0 as f32 + 3.5);
    let target = generator.as_vec3() + Vec3::splat(0.5);
    let pane = IVec3::new(x1, floor + 2, z0 + 3);
    for (name, from) in [
        ("room_front", Vec3::new(0.0, 0.0, 7.0)),
        ("room_south", Vec3::new(-5.0, 3.0, 10.0)),
        ("room_east", Vec3::new(10.0, 4.0, -2.0)),
    ] {
        for _ in 0..3 {
            if !lit(h.world()) {
                for block in ["air", "glass"] {
                    h.command(&format!(
                        "/fill {0} {1} {2} {0} {1} {2} {block} solid cuboid",
                        pane.x, pane.y, pane.z
                    ));
                    h.frames(5);
                }
                until(&mut h, lit);
            }
            let before = lit(h.world());
            shoot(&mut h, name, room + from, target, Vec3::Y);
            if before && lit(h.world()) {
                break;
            }
        }
        eprintln!("{name}: generator lit {}", lit(h.world()));
    }
    // and its screen, opened again
    camera_back_to_the_player(&mut h);
    // back at the player's eyes before it turns to the generator
    h.frames(5);
    look_at(&mut h, target);
    h.frames(10);
    right_click(&mut h);
    h.wait_for(&L::cell(FURNACE_FUEL_SLOT), SERVER);
    eprintln!("generator_screen: generator lit {}", lit(h.world()));
    h.snapshot("generator_screen");
    h.press(KeyCode::Escape);
    // the room full, the ice burnt: it goes out, for a look at the difference
    let out = until(&mut h, |w| !lit(w));
    shoot(
        &mut h,
        "room_front_out",
        room + Vec3::new(0.0, 0.0, 7.0),
        target,
        Vec3::Y,
    );
    eprintln!("room_front_out: generator out {out}");
}
