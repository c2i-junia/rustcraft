//! Pictures of Space, wave 3 (`docs/rfcs/space-living.md`), for a human to look at: the Sparrow
//! landed on the ground and coming down under its parachutes, a player in the space suit and the
//! Sparrow in the Void over the globe, the HUD's bottle gauge, and a room of glass and regolith
//! on the Pâle with its air generator lit; then, in a game in French, the pilot climbing in the
//! Sparrow's cockpit from the ground into the Void, the Sparrow landed on the Pâle, a bed and a
//! breath refused there, a base with its greenhouse, its beacon and its airlock, the still, the
//! inventory of a suited player and the Codex's guide. Seed 42 with the pack `space`, one at a
//! time (three clients at once on lavapipe can miss a picture):
//! `UI_SNAPSHOTS=1 cargo test -p client --lib e2e::space_living -- --ignored --test-threads=1`.

use bevy::camera::visibility::RenderLayers;
use bevy::input::mouse::MouseButton;
use bevy::prelude::*;
use shared::players::air::{MAX_AIR, MAX_BOTTLE};
use shared::players::armour::ArmourPiece;
use shared::players::game_mode::GameMode;
use shared::players::inventory::{FURNACE_FUEL_SLOT, FURNACE_INPUT_SLOT};
use shared::players::{Player, ViewMode, PLAYER_HEIGHT};
use shared::vehicles::VehicleId;
use shared::world::{BiomeSet, BlockId, ItemId, ItemStack};

use super::game::{hold_click, place_ahead};
use super::harness::{Harness, SCREEN, SERVER};
use super::locator::Locator as L;
use super::mobs::{look_at, right_click};
use super::places::{enter_as, enter_as_with, settle, settle_frames, shoot};
use crate::camera::CameraController;
use crate::input::data::GameAction;
use crate::player::CurrentPlayerMarker;
use crate::portal::TURNED_AWAY_LAYER;
use crate::state::{GameSet, KeyMap};
use crate::ui::hud::bottle::BottleGauge;
use crate::ui::hud::chat::ChatLine;
use crate::ui::hud::codex::{CodexPage, CodexPageBody, CodexRoot, CodexState};
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::menus::death::DEATH_TITLE;
use crate::vehicles::VehicleMeshes;
use crate::world::arrival::Arriving;
use crate::world::ClientWorldMap;

pub(super) const SEED: u32 = 42;
const RENDER: u32 = 12;
/// The centre column of the Pâle of seed 42 (`common::Pale::new(42).centre`), and a height
/// over its top face.
const PALE_TOP: Vec3 = Vec3::new(258.5, 4396.0, -756.5);

pub(super) fn packs() -> Vec<String> {
    vec!["space".to_string()]
}

pub(super) fn local_player(w: &World) -> Player {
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
pub(super) fn drawn(w: &World) -> Vec<VehicleId> {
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
pub(super) fn launch_sparrow(h: &mut Harness) -> VehicleId {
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
    until_within(h, 60, condition)
}

/// Runs frames until `condition` holds, or `seconds` went by.
pub(super) fn until_within(
    h: &mut Harness,
    seconds: u64,
    condition: impl Fn(&World) -> bool,
) -> bool {
    let start = web_time::Instant::now();
    while start.elapsed().as_secs() < seconds {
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
    let mut h = enter_as(
        "SparrowGround",
        SEED,
        &packs(),
        BiomeSet::Classic,
        RENDER,
        None,
        |player| {
            player.game_mode = GameMode::Creative;
            player.is_flying = false;
        },
    );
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
    let mut h = enter_as(
        "SuitVoid",
        SEED,
        &packs(),
        BiomeSet::Classic,
        RENDER,
        None,
        |player| {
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
        },
    );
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
    let mut h = enter_as(
        "PaleRoom",
        SEED,
        &packs(),
        BiomeSet::Classic,
        RENDER,
        None,
        |player| {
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
        },
    );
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

/// The files of a game in French: the pictures of this wave are for a French reader.
pub(super) const IN_FRENCH: [(&str, &str); 1] = [("interface.ron", "(language: Some(French))")];

/// The centre column of the Pâle of seed 42, 130 blocks east: on its top face, where it starts to
/// bend down toward its east face.
const PALE_EAST: Vec3 = Vec3::new(388.5, 4392.0, -756.5);

/// Puts the four pieces of the space suit in the armour slots of `player`.
fn wear_the_suit(player: &mut Player) {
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
}

/// Fades out the lines of the chat over the game, as a minute after they came: the answers of
/// the commands that built the scene are not in the picture.
pub(super) fn quiet_chat(h: &mut Harness) {
    let Some(long_ago) = web_time::Instant::now().checked_sub(web_time::Duration::from_secs(60))
    else {
        return;
    };
    let world = h.world_mut();
    for mut line in world.query::<&mut ChatLine>().iter_mut(world) {
        line.received = long_ago;
    }
    h.frames(3);
}

/// The slot of the inventory of the local player holding `item`.
fn slot_of(w: &World, item: ItemId) -> Option<u32> {
    local_player(w)
        .inventory
        .inner
        .iter()
        .find(|(_, stack)| stack.item_id == item)
        .map(|(slot, _)| *slot)
}

/// The top of the cockpit of the vehicle `id` (the centre of its half-high block's top) and the
/// vehicle's forward, in the world.
pub(super) fn cockpit(w: &World, id: VehicleId) -> (Vec3, Vec3) {
    let world = w.resource::<ClientWorldMap>();
    let vehicle = world.blocks.vehicles().get(id).expect("the Sparrow");
    let (cell, _) = vehicle
        .blocks()
        .find(|(_, block)| block.id == BlockId::VehicleCockpit)
        .expect("a cockpit");
    let top = vehicle.pose.to_world(cell.as_vec3() + Vec3::splat(0.5));
    (top, vehicle.pose.dir_to_world(Vec3::NEG_Z))
}

/// Seats the player in the cockpit of the vehicle `id` as a player does: standing on it, looking
/// down at it, a right click.
pub(super) fn take_the_cockpit(h: &mut Harness, id: VehicleId) {
    for attempt in 0..5 {
        let (top, _) = cockpit(h.world(), id);
        // a little off the centre of a block, which `/tp` reads as a whole number
        h.command(&format!(
            "/tp {:.3} {:.3} {:.3}",
            top.x + 0.013,
            top.y + 0.1,
            top.z + 0.013
        ));
        let aboard = until_within(h, 20, |w| {
            let player = local_player(w);
            player.on_ground && player.deck.is_some_and(|deck| deck.vehicle == id)
        });
        h.frames(10);
        let (top, forward) = cockpit(h.world(), id);
        look_at(h, top + forward * 0.2 - Vec3::Y * 0.1);
        h.frames(2);
        right_click(h);
        for _ in 0..60 {
            if local_player(h.world()).sitting.is_some() {
                return;
            }
            h.frames(1);
        }
        let player = local_player(h.world());
        eprintln!(
            "not seated after click {attempt}: aboard {aboard}, at {}, cockpit top {top}",
            player.position
        );
    }
    panic!("never seated in the cockpit");
}

/// Turns the pilot's eyes ahead of the vehicle `id`, `down` of a step ahead down (up when
/// negative).
fn look_ahead_of(h: &mut Harness, id: VehicleId, down: f32) {
    let (_, forward) = cockpit(h.world(), id);
    let world = h.world_mut();
    let eye = world
        .query_filtered::<&Transform, With<CameraController>>()
        .single(world)
        .unwrap()
        .translation;
    look_at(h, eye + forward * 10.0 - Vec3::Y * 10.0 * down);
    h.frames(10);
}

/// Runs frames until the screen is no longer covered by the card of a far move
/// (`world::arrival`): a slow frame of a picture lets a fast rocket cross chunks between two
/// frames, which the game takes for a teleport.
fn uncovered(h: &mut Harness) {
    until_within(h, 10, |w| !w.contains_resource::<Arriving>());
}

/// Shows the player from behind (`ThirdPerson`) or at its eyes, as the view key does.
fn view(h: &mut Harness, mode: ViewMode) {
    *h.world_mut().resource_mut::<ViewMode>() = mode;
    h.frames(20);
}

/// A camera held at `from` of the middle of a vehicle looking at `to` of it, while it flies: a
/// picture taken by `shoot` from a place lets a fast vehicle out of it before it is drawn.
#[derive(Resource)]
struct Chase {
    camera: Entity,
    vehicle: VehicleId,
    from: Vec3,
    to: Vec3,
}

fn follow_the_vehicle(
    chase: Option<Res<Chase>>,
    world: Res<ClientWorldMap>,
    mut cameras: Query<&mut Transform>,
) {
    let Some(chase) = chase else {
        return;
    };
    let Some((lo, hi)) = world
        .blocks
        .vehicles()
        .get(chase.vehicle)
        .and_then(|vehicle| vehicle.world_box())
    else {
        return;
    };
    let middle = (lo + hi) / 2.0;
    if let Ok(mut camera) = cameras.get_mut(chase.camera) {
        *camera =
            Transform::from_translation(middle + chase.from).looking_at(middle + chase.to, Vec3::Y);
    }
}

/// Saves the picture `name` from `from` of the middle of the vehicle `id`, looking at `to` of
/// it, the camera following it; then gives the camera back to the player.
fn chase_shot(h: &mut Harness, name: &str, id: VehicleId, from: Vec3, to: Vec3) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<Camera3d>>()
        .iter(world)
        .next()
        .unwrap();
    // every face drawn, as `shoot` does
    let layers = world
        .get::<RenderLayers>(camera)
        .cloned()
        .unwrap_or_default()
        .with(TURNED_AWAY_LAYER);
    world.entity_mut(camera).insert(layers);
    world.entity_mut(camera).remove::<CameraController>();
    world.insert_resource(Chase {
        camera,
        vehicle: id,
        from,
        to,
    });
    h.frames(5);
    uncovered(h);
    h.snapshot(name);
    h.world_mut().remove_resource::<Chase>();
    camera_back_to_the_player(h);
    h.frames(5);
}

/// Not a check: in a game in French, a suited survival player seated in the cockpit of a Sparrow
/// on the ground, then climbing on its nozzles through the Voûte into the Void: the flight line
/// over the hotbar (speed, weight in g, ergol) and the sky darkening, at its eyes, from behind
/// and from beside the rocket, its plume under it.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::space_living -- --ignored"]
fn the_pilot_climbing_in_the_sparrow_through_the_vault() {
    let mut h = enter_as_with(
        "SparrowClimb",
        SEED,
        &packs(),
        BiomeSet::Classic,
        RENDER,
        None,
        &IN_FRENCH,
        |player| {
            player.game_mode = GameMode::Survival;
            player.is_flying = false;
            wear_the_suit(player);
        },
    );
    h.app
        .add_systems(Update, follow_the_vehicle.after(GameSet::Camera));
    settle(&mut h);
    h.wait_until("the player on the ground", SERVER, |w| {
        local_player(w).on_ground
    });
    let id = launch_sparrow(&mut h);
    let held = until(&mut h, |w| sparrow(w, id).3);
    eprintln!("the Sparrow on its pad: gear held {held}");
    settle_frames(&mut h, 2.0);
    take_the_cockpit(&mut h, id);
    // the pilot's own arm left out of the pictures taken from beside the rocket
    h.hide_the_view_model();
    let pad = sparrow(h.world(), id).0;
    quiet_chat(&mut h);
    look_ahead_of(&mut h, id, 0.25);
    h.snapshot("cockpit_on_the_pad");

    h.key_down(KeyCode::Space);
    until(&mut h, |w| sparrow(w, id).0.y > pad.y + 6.0);
    chase_shot(
        &mut h,
        "liftoff",
        id,
        Vec3::new(10.0, -3.0, 12.0),
        Vec3::new(0.0, -1.5, 0.0),
    );
    // a picture takes a few seconds on lavapipe: the rocket climbs hundreds of blocks meanwhile
    look_ahead_of(&mut h, id, 0.4);
    uncovered(&mut h);
    h.snapshot("climbing_off_the_pad");
    let height = |at: f32| move |w: &World| sparrow(w, id).0.y > at;
    // under the clouds
    until_within(&mut h, 90, height(pad.y + 60.0));
    look_ahead_of(&mut h, id, 0.4);
    uncovered(&mut h);
    h.snapshot("climbing_over_the_land");
    view(&mut h, ViewMode::ThirdPerson);
    uncovered(&mut h);
    h.snapshot("climbing_over_the_land_third_person");
    view(&mut h, ViewMode::FirstPerson);
    chase_shot(
        &mut h,
        "climbing_seen_from_aside",
        id,
        Vec3::new(9.0, -6.0, 9.0),
        Vec3::new(0.0, -3.0, 0.0),
    );
    until_within(&mut h, 90, height(800.0));
    look_ahead_of(&mut h, id, 0.1);
    uncovered(&mut h);
    h.snapshot("climbing_through_the_voute");
    until_within(&mut h, 90, height(1250.0));
    look_ahead_of(&mut h, id, 0.3);
    let (at, velocity, ..) = sparrow(h.world(), id);
    eprintln!("high: at {at}, velocity {velocity}");
    uncovered(&mut h);
    h.snapshot("climbing_high");
    chase_shot(
        &mut h,
        "climbing_high_seen_from_aside",
        id,
        Vec3::new(8.0, -7.0, 8.0),
        Vec3::new(0.0, -3.0, 0.0),
    );
    let void = until_within(&mut h, 90, height(1560.0));
    eprintln!("in the Void: {void}");
    look_ahead_of(&mut h, id, 0.8);
    uncovered(&mut h);
    h.snapshot("in_the_void");
    view(&mut h, ViewMode::ThirdPerson);
    uncovered(&mut h);
    h.snapshot("in_the_void_third_person");
    view(&mut h, ViewMode::FirstPerson);
    chase_shot(
        &mut h,
        "in_the_void_seen_from_above",
        id,
        Vec3::new(6.0, 10.0, 7.0),
        Vec3::new(0.0, -8.0, 0.0),
    );
    h.key_up(KeyCode::Space);
}

/// Not a check: in a game in French, a Sparrow launched on the Pâle's top face where it bends
/// toward its east face, held on its landing gear, seen from beside it and over the edge toward
/// the globe; then a bed placed beside it refused (no air), and the player put in survival with
/// no suit: its air running out, then hurt, then the death screen.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::space_living -- --ignored"]
fn the_sparrow_landed_on_the_pale_where_nobody_breathes() {
    let mut h = enter_as_with(
        "PaleSparrow",
        SEED,
        &packs(),
        BiomeSet::Classic,
        RENDER,
        None,
        &IN_FRENCH,
        |player| {
            player.position = PALE_EAST;
            player.game_mode = GameMode::Creative;
            player.is_flying = false;
            player.inventory.inner.insert(
                0,
                ItemStack {
                    item_id: ItemId::Bedroll,
                    item_type: ItemId::Bedroll.get_default_type(),
                    nb: 1,
                },
            );
        },
    );
    settle(&mut h);
    h.wait_until("the player on the Pâle", SERVER, |w| {
        local_player(w).on_ground
    });
    let id = launch_sparrow(&mut h);
    let held = until(&mut h, |w| sparrow(w, id).3);
    eprintln!("the Sparrow on the Pâle: gear held {held}");
    settle_frames(&mut h, 3.0);
    quiet_chat(&mut h);
    h.hide_the_view_model();
    let (centre, ..) = sparrow(h.world(), id);
    shoot(
        &mut h,
        "pale_sparrow_landed",
        centre + Vec3::new(7.0, 1.0, 6.0),
        centre - Vec3::Y * 1.5,
        Vec3::Y,
    );
    shoot(
        &mut h,
        "pale_sparrow_uphill",
        centre + Vec3::new(-7.0, 2.5, -5.0),
        centre - Vec3::Y * 0.8,
        Vec3::Y,
    );
    shoot(
        &mut h,
        "pale_sparrow_over_the_edge",
        centre + Vec3::new(-14.0, 10.0, 5.0),
        centre + Vec3::new(30.0, -32.0, 0.0),
        Vec3::Y,
    );
    shoot(
        &mut h,
        "pale_sparrow_from_off_the_edge",
        centre + Vec3::new(75.0, -8.0, 25.0),
        centre,
        Vec3::Y,
    );
    // off its east face, looking down along it: the globe, far under the Pâle
    shoot(
        &mut h,
        "pale_over_the_globe",
        centre + Vec3::new(110.0, 20.0, 0.0),
        centre + Vec3::new(70.0, -200.0, 0.0),
        Vec3::Y,
    );

    // A bed, placed south of the player, away from the Sparrow, and used
    camera_back_to_the_player(&mut h);
    h.frames(5);
    {
        let world = h.world_mut();
        let mut controller = world
            .query::<&mut CameraController>()
            .single_mut(world)
            .unwrap();
        controller.angle_x = std::f32::consts::PI;
    }
    place_ahead(&mut h);
    h.frames(10);
    quiet_chat(&mut h);
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
    settle_frames(&mut h, 2.0);
    h.snapshot("bed_refused");

    // In survival, with no suit: the air runs out, then the player suffocates
    h.command("/gamemode survival");
    h.wait_until("in survival", SERVER, |w| {
        local_player(w).game_mode == GameMode::Survival
    });
    quiet_chat(&mut h);
    {
        let world = h.world_mut();
        let mut controller = world
            .query::<&mut CameraController>()
            .single_mut(world)
            .unwrap();
        // west, away from the Sparrow, over the Pâle
        controller.angle_x = std::f32::consts::FRAC_PI_2;
        controller.angle_y = 0.15;
    }
    until(&mut h, |w| local_player(w).air < MAX_AIR / 2);
    h.snapshot("out_of_air");
    until(&mut h, |w| local_player(w).health < 14);
    h.snapshot("suffocating");
    h.wait_for(&L::lang(DEATH_TITLE), SERVER);
    h.frames(20);
    eprintln!("death cause: {:?}", local_player(h.world()).death_cause);
    h.snapshot("death_suffocated");
}

/// Not a check: in a game in French, a base on the Pâle's top face: a room of glass under a roof
/// of regolith, its air generator lit with ice through its screen, a greenhouse of crops on tilled
/// soil under hanging lanterns, a respawn beacon used, and an airlock of regolith on its east
/// side, two doors placed by hand, an air pump in the wall and a lever beside it.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::space_living -- --ignored"]
fn a_base_with_its_greenhouse_beacon_and_airlock_on_the_pale() {
    let mut h = enter_as_with(
        "PaleBase",
        SEED,
        &packs(),
        BiomeSet::Classic,
        RENDER,
        None,
        &IN_FRENCH,
        |player| {
            player.position = PALE_TOP;
            player.game_mode = GameMode::Creative;
            player.is_flying = false;
            for (slot, item_id, nb) in [
                (0, ItemId::AirGenerator, 1),
                (1, ItemId::Lever, 1),
                (2, ItemId::Door, 2),
                (9, ItemId::Ice, 16),
            ] {
                player.inventory.inner.insert(
                    slot,
                    ItemStack {
                        item_id,
                        item_type: item_id.get_default_type(),
                        nb,
                    },
                );
            }
        },
    );
    settle(&mut h);
    h.wait_until("the player on the Pâle", SERVER, |w| {
        local_player(w).on_ground
    });
    let at = feet(h.world()).floor().as_ivec3();
    let floor = at.y - 1;
    let (x0, z0) = (at.x - 4, at.z - 3);
    let (x1, z1) = (at.x + 4, at.z + 3);
    let fill = |h: &mut Harness, a: IVec3, b: IVec3, block: &str, how: &str| {
        h.command(&format!(
            "/fill {} {} {} {} {} {} {block} {how} cuboid",
            a.x, a.y, a.z, b.x, b.y, b.z
        ));
    };
    let cell = |h: &mut Harness, a: IVec3, block: &str| fill(h, a, a, block, "solid");
    // the ground, cleared over it, the room, and the airlock east of it
    fill(
        &mut h,
        IVec3::new(x0, floor, z0),
        IVec3::new(x1 + 3, floor, z1),
        "space_regolith",
        "solid",
    );
    fill(
        &mut h,
        IVec3::new(x0, floor + 1, z0),
        IVec3::new(x1 + 3, floor + 5, z1),
        "air",
        "solid",
    );
    fill(
        &mut h,
        IVec3::new(x0, floor + 1, z0),
        IVec3::new(x1, floor + 3, z1),
        "glass",
        "walls",
    );
    fill(
        &mut h,
        IVec3::new(x0, floor + 4, z0),
        IVec3::new(x1, floor + 4, z1),
        "space_regolith",
        "solid",
    );
    fill(
        &mut h,
        IVec3::new(x1 + 1, floor + 1, at.z - 1),
        IVec3::new(x1 + 3, floor + 3, at.z + 2),
        "space_regolith",
        "solid",
    );
    fill(
        &mut h,
        IVec3::new(x1 + 1, floor + 1, at.z),
        IVec3::new(x1 + 2, floor + 2, at.z + 1),
        "air",
        "solid",
    );
    // the greenhouse: a row of crops along the south wall, lanterns hanging over it
    fill(
        &mut h,
        IVec3::new(x0 + 1, floor, z1 - 1),
        IVec3::new(x1 - 1, floor, z1 - 1),
        "tilled_soil",
        "solid",
    );
    for (from, to, crop) in [
        (x0 + 1, x0 + 2, "ripe_rye"),
        (x0 + 3, x0 + 4, "tall_carrots"),
        (x0 + 5, x1 - 1, "tall_potatoes"),
    ] {
        fill(
            &mut h,
            IVec3::new(from, floor + 1, z1 - 1),
            IVec3::new(to, floor + 1, z1 - 1),
            crop,
            "solid",
        );
    }
    for x in [x0 + 2, x1 - 2] {
        cell(&mut h, IVec3::new(x, floor + 3, z1 - 1), "hanging_lantern");
    }
    let beacon = IVec3::new(x0 + 1, floor + 1, z0 + 1);
    cell(&mut h, beacon, "respawn_beacon");
    // the pump in the east wall, beside the door to the airlock
    let pump = IVec3::new(x1, floor + 2, at.z + 1);
    cell(&mut h, pump, "air_pump");
    fill(
        &mut h,
        IVec3::new(x1, floor + 1, at.z),
        IVec3::new(x1, floor + 2, at.z),
        "air",
        "solid",
    );
    fill(
        &mut h,
        IVec3::new(x1 + 3, floor + 1, at.z),
        IVec3::new(x1 + 3, floor + 2, at.z),
        "air",
        "solid",
    );
    settle_frames(&mut h, 2.0);

    // By hand, as a player does: the generator (`/fill` would put it without its furnace), the
    // doors, turned the way the player looks, and the lever on the pump's side
    let place =
        |h: &mut Harness, key: KeyCode, face: Vec3, what: &str, done: &dyn Fn(&World) -> bool| {
            h.press(key);
            h.frames(3);
            look_at(h, face);
            h.frames(10);
            right_click(h);
            let placed = until_within(h, 20, done);
            eprintln!("{what} placed: {placed}");
            h.frames(10);
        };
    let block_at = |at: IVec3, id: BlockId| {
        move |w: &World| {
            w.resource::<ClientWorldMap>()
                .blocks
                .get_block(at)
                .is_some_and(|block| block.id == id)
        }
    };
    let generator = IVec3::new(at.x, floor + 1, z0 + 1);
    place(
        &mut h,
        KeyCode::Digit1,
        Vec3::new(
            generator.x as f32 + 0.5,
            floor as f32 + 1.0,
            generator.z as f32 + 0.5,
        ),
        "the generator",
        &block_at(generator, BlockId::AirGenerator),
    );
    // the inner door, from two steps west of it
    h.command(&format!("/tp {} {} {}", x1 - 2, floor + 1, at.z));
    until(&mut h, |w| (feet(w).x - (x1 - 2) as f32 - 0.5).abs() < 0.6);
    settle_frames(&mut h, 1.0);
    let inner = IVec3::new(x1, floor + 1, at.z);
    place(
        &mut h,
        KeyCode::Digit3,
        Vec3::new(
            inner.x as f32 + 0.5,
            floor as f32 + 1.0,
            inner.z as f32 + 0.5,
        ),
        "the inner door",
        &block_at(inner, BlockId::Door),
    );
    place(
        &mut h,
        KeyCode::Digit2,
        Vec3::new(
            pump.x as f32 - 0.01,
            pump.y as f32 + 0.5,
            pump.z as f32 + 0.5,
        ),
        "the lever",
        &block_at(pump - IVec3::X, BlockId::Lever),
    );
    // the outer door, from in the airlock
    h.command(&format!("/tp {} {} {}", x1 + 1, floor + 1, at.z + 1));
    until(&mut h, |w| (feet(w).x - (x1 + 1) as f32 - 0.5).abs() < 0.6);
    settle_frames(&mut h, 1.0);
    let outer = IVec3::new(x1 + 3, floor + 1, at.z);
    place(
        &mut h,
        KeyCode::Digit3,
        Vec3::new(
            outer.x as f32 + 0.5,
            floor as f32 + 1.0,
            outer.z as f32 + 0.5,
        ),
        "the outer door",
        &block_at(outer, BlockId::Door),
    );
    h.command(&format!("/tp {} {} {}", at.x, floor + 1, at.z));
    until(&mut h, |w| (feet(w).x - at.x as f32 - 0.5).abs() < 0.6);
    settle_frames(&mut h, 1.0);

    // the generator given ice through its screen
    let target = generator.as_vec3() + Vec3::splat(0.5);
    look_at(&mut h, target);
    h.frames(10);
    right_click(&mut h);
    h.wait_for(&L::cell(FURNACE_FUEL_SLOT), SERVER);
    h.click(&L::cell(9));
    h.click(&L::cell(FURNACE_FUEL_SLOT));
    let lit = block_at(generator, BlockId::LitAirGenerator);
    let was_lit = until(&mut h, lit);
    eprintln!("the generator lit: {was_lit}");
    h.press(KeyCode::Escape);
    h.frames(3);
    // the room full, the generator goes out: the beacon used then, the respawn point set where
    // the air is breathed
    let full = until(&mut h, |w| !lit(w));
    eprintln!("the room full: {full}");
    look_at(&mut h, beacon.as_vec3() + Vec3::splat(0.5));
    h.frames(10);
    quiet_chat(&mut h);
    right_click(&mut h);
    settle_frames(&mut h, 2.0);
    h.snapshot("beacon_used");

    // lit again for the pictures: a pane of the north wall taken out and put back, a leak, then
    // a room to fill again
    let pane = IVec3::new(x0 + 3, floor + 2, z0);
    let relight = |h: &mut Harness| {
        if lit(h.world()) {
            return;
        }
        for block in ["air", "glass"] {
            cell(h, pane, block);
            h.frames(5);
        }
        until(h, lit);
        quiet_chat(h);
    };
    quiet_chat(&mut h);
    h.hide_the_view_model();
    let base = |x: f32, y: f32, z: f32| Vec3::new(x, floor as f32 + y, z);
    let (fx0, fx1, fz, fz0, fz1) = (x0 as f32, x1 as f32, at.z as f32, z0 as f32, z1 as f32);
    for (name, from, to) in [
        (
            "base_overview",
            base(fx0 - 7.0, 9.0, fz1 + 9.0),
            base(fx0 + 6.0, 1.0, fz),
        ),
        (
            "greenhouse_through_the_glass",
            base(fx0 + 4.5, 2.6, fz1 + 4.0),
            base(fx0 + 4.5, 1.2, fz1 - 0.5),
        ),
        (
            "greenhouse_inside",
            base(fx1 - 0.7, 3.2, fz0 + 1.0),
            base(fx0 + 2.5, 1.0, fz1 - 0.5),
        ),
        (
            "beacon_and_generator",
            base(fx0 + 4.0, 2.8, fz0 + 3.8),
            base(fx0 + 2.5, 1.2, fz0 + 1.5),
        ),
        (
            "airlock_from_the_base",
            base(fx1 - 3.5, 2.5, fz - 1.5),
            base(fx1, 1.8, fz + 0.8),
        ),
        (
            "lever_on_the_pump",
            base(fx1 - 2.2, 2.4, fz + 3.0),
            base(fx1 - 0.5, 2.5, fz + 1.5),
        ),
        (
            "airlock_inside",
            base(fx1 + 2.85, 2.6, fz + 0.15),
            base(fx1, 1.8, fz + 1.0),
        ),
        (
            "airlock_from_outside",
            base(fx1 + 9.0, 5.0, fz + 0.5),
            base(fx1 + 3.0, 1.5, fz + 0.5),
        ),
    ] {
        relight(&mut h);
        shoot(&mut h, name, from, to, Vec3::Y);
        eprintln!("{name}: generator lit {}", lit(h.world()));
    }
}

/// Not a check: in a game in French, on the ground by the spawn, a suited survival player: a
/// still placed by hand and fed coal and kelp, distilling ergol in its screen; the inventory
/// with the suit worn and the parts of a rocket; the Codex open on the guide "Living in space".
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::space_living -- --ignored"]
fn the_still_the_inventory_and_the_guide_of_a_suited_player() {
    let mut h = enter_as_with(
        "SpaceScreens",
        SEED,
        &packs(),
        BiomeSet::Classic,
        RENDER,
        None,
        &IN_FRENCH,
        |player| {
            player.game_mode = GameMode::Survival;
            player.is_flying = false;
            wear_the_suit(player);
        },
    );
    settle(&mut h);
    h.wait_until("the player on the ground", SERVER, |w| {
        local_player(w).on_ground
    });
    for give in ["still 1", "coal 8", "kelp 16"] {
        h.command(&format!("/give {give}"));
        h.frames(5);
    }
    let still = ItemId::from_name("still").expect("the still");
    h.wait_until("the kelp given", SERVER, |w| {
        slot_of(w, still).is_some() && slot_of(w, ItemId::Kelp).is_some()
    });
    let slot = slot_of(h.world(), still).unwrap();
    eprintln!("the still in slot {slot}");
    h.press(KeyCode::Digit1);
    h.frames(3);
    let placed = place_ahead(&mut h);
    eprintln!("the still at {placed}");
    right_click(&mut h);
    h.wait_for(&L::cell(FURNACE_FUEL_SLOT), SERVER);
    let coal = slot_of(h.world(), ItemId::Coal).unwrap();
    h.click(&L::cell(coal));
    h.click(&L::cell(FURNACE_FUEL_SLOT));
    let kelp = slot_of(h.world(), ItemId::Kelp).unwrap();
    h.click(&L::cell(kelp));
    h.click(&L::cell(FURNACE_INPUT_SLOT));
    // the cursor out of the screen, its tooltip off the slots
    h.hover_at(Vec2::new(40.0, 40.0));
    settle_frames(&mut h, 3.0);
    quiet_chat(&mut h);
    h.snapshot("still_distilling");
    settle_frames(&mut h, 10.0);
    h.snapshot("still_distilled");
    h.press(KeyCode::Escape);
    h.frames(5);
    let player = local_player(h.world()).position;
    let still_at = placed.as_vec3() + Vec3::splat(0.5);
    shoot(
        &mut h,
        "still_block",
        still_at + (player - still_at).normalize() * 2.5 + Vec3::Y * 1.2,
        still_at,
        Vec3::Y,
    );
    camera_back_to_the_player(&mut h);
    h.frames(5);

    for give in [
        "rocket_nozzle 4",
        "ergol_tank 4",
        "vehicle_cockpit 1",
        "landing_gear 4",
        "vehicle_parachute 2",
        "ergol 32",
        "air_generator 1",
        "air_pump 1",
        "respawn_beacon 1",
    ] {
        h.command(&format!("/give {give}"));
        h.frames(5);
    }
    settle_frames(&mut h, 2.0);
    let key = h.world().resource::<KeyMap>().map[&GameAction::ToggleInventory][0];
    h.press(key);
    h.frames(30);
    h.snapshot("inventory_suit_and_rocket_parts");
    if let Some(nozzle) = ItemId::from_name("rocket_nozzle").and_then(|id| slot_of(h.world(), id)) {
        h.hover(&L::cell(nozzle));
        h.frames(10);
        h.snapshot("inventory_rocket_nozzle");
        // R over a slot shows the recipes of its item
        h.press(KeyCode::KeyR);
        h.frames(20);
        h.snapshot("recipe_rocket_nozzle");
    }
    h.press(KeyCode::Escape);
    h.frames(5);

    h.world_mut()
        .resource_mut::<CodexState>()
        .open(CodexPage::Guide("living-in-space".into()));
    let key = h.world().resource::<KeyMap>().map[&GameAction::OpenCodex][0];
    h.press(key);
    h.wait_for(&L::marker::<CodexRoot>(), SCREEN);
    settle_frames(&mut h, 2.0);
    h.snapshot("codex_living_in_space");
    h.hover(&L::marker::<CodexPageBody>());
    for (name, lines) in [
        ("codex_living_in_space_rooms", -6.0),
        ("codex_living_in_space_rockets", -6.0),
        ("codex_living_in_space_sparrow", -6.0),
        ("codex_living_in_space_good_to_know", -3.0),
        ("codex_living_in_space_past_its_end", -6.0),
    ] {
        h.scroll(lines);
        h.frames(20);
        h.snapshot(name);
    }
}
