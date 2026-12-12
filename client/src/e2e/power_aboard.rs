//! Pictures of electricity aboard (`docs/rfcs/electricity-aboard.md`), for a human to look at: a
//! solar car driven on grass, the charge of its battery on its driver's line; a ship of ion
//! thrusters in the Void, their cyan jets lit; the same ship anchored at a dock, its plug against
//! a shore socket fed by a generator; a glass room on the Pâle breathed by an air regenerator
//! run on solar panels; and the multimeter reading a battery aboard. Seed 42 (the pack `space`
//! for the Void and the Pâle), one at a time:
//! `UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::power_aboard -- --ignored --test-threads=1`.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use shared::players::game_mode::GameMode;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::vehicles::{Vehicle, VehicleId};
use shared::world::power::{state, PowerStatus};
use shared::world::{BiomeSet, BlockId, ItemId, ItemStack};

use super::game::hold_click;
use super::harness::{Harness, SCREEN, SERVER};
use super::locator::Locator as L;
use super::mobs::{look_at, right_click};
use super::places::{enter_as, settle, settle_frames, shoot};
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::portal::TURNED_AWAY_LAYER;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::GENERATOR_TITLE;
use crate::vehicles::VehicleMeshes;
use crate::world::power::meter::{MeterCard, MeterReadings};
use crate::world::ClientWorldMap;

const SEED: u32 = 42;
const RENDER: u32 = 12;
/// The centre column of the Pâle of seed 42 (`common::Pale::new(42).centre`), and a height
/// over its top face.
const PALE_TOP: Vec3 = Vec3::new(258.5, 4396.0, -756.5);

/// A car of planks on four wheels, driven by an electric motor at its back, a battery over it;
/// two posts of power cable lift a canopy of solar panels over the driver, all touching.
const SOLAR_CAR: &str = r#"(
    palette: {
        'P': "oak_planks",
        'C': "vehicle_core",
        'H': "vehicle_helm@north",
        'M': "electric_motor@south",
        'L': "vehicle_wheel@west",
        'R': "vehicle_wheel@east",
        'B': "battery@south",
        'K': "power_cable",
        'S': "solar_panel",
    },
    layers: [
        ["LPPPR", ".PPP.", ".PCP.", ".PPP.", "LPMPR"],
        [".....", "..H..", ".....", ".....", ".KBK."],
        [".....", ".....", ".....", ".....", ".K.K."],
        [".....", ".....", ".....", ".....", ".K.K."],
        [".....", ".SSS.", ".SSS.", ".SSS.", ".SSS."],
    ],
    origin: (2, 0, 2),
)"#;

/// A skiff of iron kept level by a gyroscope: a helm at its bow; at its stern three batteries, a
/// ship plug on its left side, cables to four ion thrusters pushing it ahead around its centre
/// of mass, and a roof of solar panels over them.
const VOLT: &str = r#"(
    palette: {
        'I': "iron_block",
        'C': "vehicle_core",
        'Y': "vehicle_gyroscope",
        'H': "vehicle_helm@north",
        'B': "battery@north",
        'X': "ship_plug@west",
        'K': "power_cable",
        'J': "ion_thruster@south",
        'S': "solar_panel",
    },
    layers: [
        [".III.", "IIIII", "IIIII", "IYCII", "IIIII", "IIIII", ".JIJ."],
        [".....", "..H..", ".....", ".....", "XBBBI", "IKKKI", ".J.J."],
        [".....", ".....", ".....", ".....", "SSSSS", "SSSSS", "....."],
    ],
    origin: (2, 0, 3),
)"#;

/// The seconds a line of the chat takes to fade, the answers of the commands among them: waited
/// out before a picture.
const CHAT_FADES: f64 = 9.0;

fn space() -> Vec<String> {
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

/// Puts `nb` of `item_id` in the slot `slot` of `player`.
fn give(player: &mut Player, slot: u32, item_id: ItemId, nb: u32) {
    player.inventory.inner.insert(
        slot,
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        },
    );
}

/// Runs frames until `condition` holds, or `seconds` went by; whether it held.
fn until(h: &mut Harness, seconds: u64, condition: impl Fn(&World) -> bool) -> bool {
    let start = web_time::Instant::now();
    while start.elapsed().as_secs() < seconds {
        if condition(h.world()) {
            return true;
        }
        h.frames(1);
    }
    condition(h.world())
}

/// What `read` reads of the vehicle `id`, as the client holds it.
fn of_vehicle<T>(w: &World, id: VehicleId, read: impl FnOnce(&Vehicle) -> T) -> T {
    let world = w.resource::<ClientWorldMap>();
    read(world.blocks.vehicles().get(id).expect("the vehicle"))
}

/// The cell of the first block `id` of the grid of the vehicle `vehicle`.
fn cell_of(w: &World, vehicle: VehicleId, id: BlockId) -> IVec3 {
    of_vehicle(w, vehicle, |v| {
        v.blocks()
            .find(|(_, block)| block.id == id)
            .map(|(cell, _)| cell)
            .expect("the block aboard")
    })
}

/// The world point of the point `local` of the grid of the vehicle `id`.
fn to_world(w: &World, id: VehicleId, local: Vec3) -> Vec3 {
    of_vehicle(w, id, |v| v.pose.to_world(local))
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

/// Saves `text` as the player's blueprint `name`, which `/vehicle spawn` reads.
fn write_blueprint(h: &Harness, name: &str, text: &str) {
    let blueprints = h.folder().join("blueprints");
    std::fs::create_dir_all(&blueprints).unwrap();
    std::fs::write(blueprints.join(format!("{name}.ron")), text).unwrap();
}

/// Turns the player to the north, a little down: a vehicle launched then faces north, its grid's
/// axes the world's.
fn face_north(h: &mut Harness) {
    let eye = local_player(h.world()).position + Vec3::Y * 0.6;
    look_at(h, eye + Vec3::new(0.0, -2.0, -10.0));
    h.frames(10);
}

/// Launches the blueprint `name` in front of the player, anchored where it appears when
/// `anchored`, and waits for it to be drawn.
fn launch(h: &mut Harness, name: &str, anchored: bool) -> VehicleId {
    let before = drawn(h.world());
    h.command(&format!("/vehicle spawn {name}"));
    if anchored {
        h.command("/vehicle anchor");
    }
    h.wait_until("the vehicle drawn", SERVER, |w| {
        drawn(w).len() > before.len()
    });
    let id = drawn(h.world())
        .into_iter()
        .find(|id| !before.contains(id))
        .unwrap();
    if anchored {
        h.wait_until("the vehicle anchored", SERVER, |w| {
            of_vehicle(w, id, |v| v.anchored)
        });
    }
    // its meshes made and its parts placed
    h.frames(20);
    id
}

/// Fills the box from `a` to `b` with `block`.
fn fill(h: &mut Harness, a: IVec3, b: IVec3, block: &str) {
    h.command(&format!(
        "/fill {} {} {} {} {} {} {block} solid cuboid",
        a.x, a.y, a.z, b.x, b.y, b.z
    ));
}

/// Makes a field of grass around `feet`, flat at its height and open to the sky: `half` blocks
/// to its sides and to the south, `north` blocks to the north.
fn flatten(h: &mut Harness, feet: IVec3, half: i32, north: i32) {
    let lo = feet - IVec3::new(half, 0, north);
    let hi = feet + IVec3::new(half, 0, half);
    fill(h, lo - IVec3::Y * 4, hi - IVec3::Y * 2, "dirt");
    fill(h, lo - IVec3::Y, hi - IVec3::Y, "grass");
    fill(h, lo, hi + IVec3::Y * 24, "air");
    settle_frames(h, 2.0);
}

/// The top of the helm of the vehicle `id` (the centre of its half-high block's top) and the
/// vehicle's forward, in the world.
fn helm_and_forward(w: &World, id: VehicleId) -> (Vec3, Vec3) {
    let cell = cell_of(w, id, BlockId::VehicleHelm);
    of_vehicle(w, id, |v| {
        (
            v.pose.to_world(cell.as_vec3() + Vec3::splat(0.5)),
            v.pose.dir_to_world(Vec3::NEG_Z),
        )
    })
}

/// Seats the player at the helm of the vehicle `id` as a player does: over the helm, looking down
/// at it, a right click. Then looks ahead with the vehicle. A flying player stays over the deck:
/// on that of a ship in space, only the mouse turns the view.
fn take_the_helm(h: &mut Harness, id: VehicleId) {
    let over = if local_player(h.world()).is_flying {
        0.7
    } else {
        0.1
    };
    for attempt in 0..4 {
        let (helm, _) = helm_and_forward(h.world(), id);
        // a little off the centre of a block, which `/tp` reads as a whole number
        h.command(&format!(
            "/tp {:.3} {:.3} {:.3}",
            helm.x + 0.013,
            helm.y + over,
            helm.z + 0.013
        ));
        until(h, 20, |w| local_player(w).position.distance(helm) < 2.5);
        h.frames(20);
        let (helm, forward) = helm_and_forward(h.world(), id);
        look_at(h, helm + forward * 0.2 - Vec3::Y * 0.1);
        h.frames(2);
        right_click(h);
        if until(h, 10, |w| local_player(w).sitting.is_some()) {
            let (helm, forward) = helm_and_forward(h.world(), id);
            look_at(h, helm + forward * 20.0 - Vec3::Y);
            h.frames(10);
            return;
        }
        eprintln!("not seated after click {attempt}");
    }
    panic!("not seated at the helm");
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
    h.frames(5);
}

/// Saves the picture `name` from a camera that follows the vehicle `id` for a while: at `from`
/// in its grid, looking at `to`, as `places::shoot` takes one, ahead of it by what it moves in
/// a frame.
fn shoot_following(h: &mut Harness, name: &str, id: VehicleId, from: Vec3, to: Vec3) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<Camera3d>>()
        .iter(world)
        .next()
        .unwrap();
    let layers = world
        .get::<RenderLayers>(camera)
        .cloned()
        .unwrap_or_default()
        .with(TURNED_AWAY_LAYER);
    world
        .entity_mut(camera)
        .insert(layers)
        .remove::<CameraController>();
    for _ in 0..12 {
        let lead =
            of_vehicle(h.world(), id, |v| v.velocity) * h.world().resource::<Time>().delta_secs();
        let at = to_world(h.world(), id, from) + lead;
        let target = to_world(h.world(), id, to) + lead;
        *h.world_mut().get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(at).looking_at(target, Vec3::Y);
        h.frames(1);
    }
    h.snapshot(name);
}

/// The status the multimeter last read at `at`, on the grid of `vehicle` or in the world.
fn reading(w: &World, vehicle: Option<VehicleId>, at: IVec3) -> Option<PowerStatus> {
    w.resource::<MeterReadings>()
        .last
        .as_ref()
        .filter(|(reading, _)| reading.vehicle == vehicle && reading.at == at)
        .map(|(reading, _)| reading.device.status)
}

/// Not a check: a car with a roof of solar panels, a battery and an electric motor, on grass at
/// noon, its driver's line reading its charge; the driver stood up behind it, its multimeter
/// aimed at the battery aboard; then the car driven ahead on its motor.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::power_aboard -- --ignored"]
fn a_solar_car_on_grass_and_the_multimeter_on_its_battery() {
    let mut h = enter_as(
        "SolarCar",
        SEED,
        &[],
        BiomeSet::Classic,
        RENDER,
        None,
        |player| {
            player.game_mode = GameMode::Creative;
            player.is_flying = false;
            give(player, 1, ItemId::Multimeter, 1);
        },
    );
    h.command("/gamerule mob_spawning false");
    settle(&mut h);
    h.wait_until("the player on the ground", SERVER, |w| {
        local_player(w).on_ground
    });
    let ground = feet(h.world()).floor().as_ivec3();
    // a long field to the north, the way it drives
    flatten(&mut h, ground, 24, 150);
    write_blueprint(&h, "solar_car", SOLAR_CAR);
    face_north(&mut h);
    let id = launch(&mut h, "solar_car", false);
    settle_frames(&mut h, 2.0);
    take_the_helm(&mut h, id);
    let charged = until(&mut h, 90, |w| {
        of_vehicle(w, id, |v| v.charge.is_some_and(|charge| charge >= 15))
    });
    eprintln!(
        "charged by its panels: {charged}, {:?}",
        of_vehicle(h.world(), id, |v| v.charge)
    );

    settle_frames(&mut h, CHAT_FADES);

    // 01, parked: third person, for the driver to show
    h.press(KeyCode::F5);
    let at = to_world(h.world(), id, Vec3::new(0.5, 1.9, 0.5));
    let back = of_vehicle(h.world(), id, |v| v.pose.dir_to_world(Vec3::Z));
    let right = of_vehicle(h.world(), id, |v| v.pose.dir_to_world(Vec3::X));
    shoot(
        &mut h,
        "01_solar_car_parked",
        at + back * 4.5 + right * 5.5 + Vec3::Y * 4.2,
        at,
        Vec3::Y,
    );

    // 05: stood up, behind the car, the multimeter aimed at the front of its battery. Anchored,
    // as a car nobody drives rolls freely; and before the drive, as on a loaded machine the
    // server goes on while the client draws a frame, and a car driven rolls off the field
    camera_back_to_the_player(&mut h);
    h.command("/vehicle anchor");
    h.wait_until("the car anchored", SERVER, |w| {
        of_vehicle(w, id, |v| v.anchored)
    });
    // third person from behind, then from the front, then the first person again
    h.press(KeyCode::F5);
    h.press(KeyCode::F5);
    h.key_down(KeyCode::ShiftLeft);
    until(&mut h, 10, |w| local_player(w).sitting.is_none());
    h.key_up(KeyCode::ShiftLeft);
    let battery = cell_of(h.world(), id, BlockId::Battery);
    let front = to_world(h.world(), id, battery.as_vec3() + Vec3::new(0.5, 0.5, 1.0));
    // within two blocks of the car's box, from where its blocks can be aimed at
    let stand = front + back * 1.8 + right * 0.8;
    h.command(&format!(
        "/tp {:.3} {:.3} {:.3}",
        stand.x + 0.013,
        ground.y as f32 + 0.013,
        stand.z + 0.013
    ));
    until(&mut h, 20, |w| {
        feet(w).xz().distance(stand.xz()) < 0.5 && local_player(w).on_ground
    });
    h.frames(10);
    h.press(KeyCode::Digit2);
    look_at(&mut h, front);
    h.wait_for(&L::marker::<MeterCard>(), SERVER);
    settle_frames(&mut h, CHAT_FADES);
    let read = until(&mut h, 30, |w| reading(w, Some(id), battery).is_some());
    eprintln!(
        "the battery aboard read: {read}, {:?}",
        reading(h.world(), Some(id), battery)
    );
    h.frames(10);
    h.snapshot("05_meter_aboard");

    // 01, driven ahead on its motor
    h.press(KeyCode::Digit1);
    take_the_helm(&mut h, id);
    h.command("/vehicle anchor");
    settle_frames(&mut h, CHAT_FADES);
    h.press(KeyCode::F5);
    h.key_down(KeyCode::KeyW);
    let rolling = until(&mut h, 20, |w| {
        of_vehicle(w, id, |v| v.velocity.length() > 2.0)
    });
    eprintln!(
        "rolling: {rolling}, powered {}",
        of_vehicle(h.world(), id, |v| v.powered)
    );
    shoot_following(
        &mut h,
        "01_solar_car",
        id,
        Vec3::new(5.4, 5.0, 8.4),
        Vec3::new(0.5, 1.9, 0.5),
    );
}

/// Not a check: the skiff of ion thrusters in the Void over the spawn, its batteries charged by
/// its panels in the Void's sun, driven ahead: the cyan jets of its thrusters, the charge on its
/// driver's line.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::power_aboard -- --ignored"]
fn a_ship_of_ion_thrusters_in_the_void() {
    let mut h = enter_as(
        "IonVoid",
        SEED,
        &space(),
        BiomeSet::Classic,
        RENDER,
        None,
        |player| {
            player.position = Vec3::new(0.5, 1700.0, 0.5);
            player.game_mode = GameMode::Creative;
            player.is_flying = true;
        },
    );
    settle(&mut h);
    write_blueprint(&h, "volt", VOLT);
    face_north(&mut h);
    let id = launch(&mut h, "volt", false);
    take_the_helm(&mut h, id);
    let charged = until(&mut h, 120, |w| {
        of_vehicle(w, id, |v| v.charge.is_some_and(|charge| charge >= 15))
    });
    eprintln!(
        "charged in the Void: {charged}, {:?}",
        of_vehicle(h.world(), id, |v| v.charge)
    );
    h.key_down(KeyCode::KeyW);
    let going = until(&mut h, 20, |w| {
        of_vehicle(w, id, |v| v.powered && v.velocity.length() > 0.5)
    });
    eprintln!(
        "going on its ions: {going}, at {:.1} b/s",
        of_vehicle(h.world(), id, |v| v.velocity.length())
    );
    // the jets leave the stern (+Z of the grid), low in it; the main picture first, while the
    // ship is slow
    let stern = Vec3::new(0.5, 1.0, 3.5);
    for (name, from, to) in [
        (
            "02_ion_void",
            Vec3::new(3.0, 3.0, 6.0),
            Vec3::new(0.0, -0.8, -1.5),
        ),
        (
            "02_ion_void_wide",
            Vec3::new(-6.0, 4.5, 8.0),
            Vec3::new(0.0, -0.6, -2.0),
        ),
    ] {
        shoot_following(&mut h, name, id, stern + from, stern + to);
    }
    eprintln!(
        "after: powered {}, charge {:?}",
        of_vehicle(h.world(), id, |v| v.powered),
        of_vehicle(h.world(), id, |v| v.charge)
    );
    h.key_up(KeyCode::KeyW);
}

/// Not a check: the skiff anchored at a dock on grass, its ship plug against a shore socket, the
/// socket fed by a generator burning coal through cables; then the multimeter on the plug.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::power_aboard -- --ignored"]
fn a_ship_plugged_in_at_a_dock() {
    let mut h = enter_as(
        "ShorePlug",
        SEED,
        &[],
        BiomeSet::Classic,
        RENDER,
        None,
        |player| {
            player.game_mode = GameMode::Creative;
            player.is_flying = false;
            give(player, 1, ItemId::Multimeter, 1);
            give(player, 9, ItemId::Coal, 16);
        },
    );
    h.command("/gamerule mob_spawning false");
    settle(&mut h);
    h.wait_until("the player on the ground", SERVER, |w| {
        local_player(w).on_ground
    });
    let ground = feet(h.world()).floor().as_ivec3();
    flatten(&mut h, ground, 24, 24);
    write_blueprint(&h, "volt", VOLT);
    face_north(&mut h);
    let id = launch(&mut h, "volt", true);

    // the world cell the plug's front rests against, out of the ship's side, and along it
    let plug = cell_of(h.world(), id, BlockId::ShipPlug);
    let (out, along) = of_vehicle(h.world(), id, |v| {
        (
            v.pose.dir_to_world(Vec3::NEG_X).round().as_ivec3(),
            v.pose.dir_to_world(Vec3::Z).round().as_ivec3(),
        )
    });
    let felt = to_world(h.world(), id, plug.as_vec3() + Vec3::splat(0.5)) + out.as_vec3() * 0.6;
    let socket = felt.floor().as_ivec3();
    // a dock of planks at the height of the deck, the socket on it, cables out to a generator
    // and a battery
    let (a, b) = (socket - along * 3, socket + out * 4 + along * 3);
    fill(
        &mut h,
        a.min(b) - IVec3::Y,
        a.max(b) - IVec3::Y,
        "oak_planks",
    );
    fill(&mut h, socket, socket, "shore_socket");
    fill(&mut h, socket + out, socket + out * 2, "power_cable");
    let generator = socket + out * 3;
    fill(&mut h, generator, generator, "combustion_generator");
    fill(&mut h, generator + along, generator + along, "battery");
    h.wait_until("the dock built", SERVER, |w| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(generator)
            .is_some_and(|block| block.id == BlockId::CombustionGenerator)
    });
    settle_frames(&mut h, 1.0);

    // coal put in the generator from its dialog, as a player does
    let stand = generator - along * 2;
    h.command(&format!(
        "/tp {:.3} {:.3} {:.3}",
        stand.x as f32 + 0.513,
        stand.y as f32 + 0.013,
        stand.z as f32 + 0.513
    ));
    until(&mut h, 20, |w| {
        feet(w).distance(stand.as_vec3() + Vec3::new(0.5, 0.0, 0.5)) < 0.7
            && local_player(w).on_ground
    });
    let face = generator.as_vec3() + Vec3::splat(0.5) - along.as_vec3() * 0.5;
    h.aim_at(face, generator);
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
    h.wait_for(&L::lang(GENERATOR_TITLE), SCREEN);
    h.key_down(KeyCode::ShiftLeft);
    h.click(&L::cell(9));
    h.key_up(KeyCode::ShiftLeft);
    h.wait_until("the generator lit", SERVER, |w| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(generator)
            .is_some_and(|block| block.id == BlockId::LitCombustionGenerator)
    });
    h.press(KeyCode::KeyE);

    let socket_live = |w: &World| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(socket)
            .is_some_and(|block| block.level & state::LIVE != 0)
    };
    let plug_live = |w: &World| {
        of_vehicle(w, id, |v| {
            v.block(plug)
                .is_some_and(|block| block.level & state::LIVE != 0)
        })
    };
    let live = until(&mut h, 60, |w| socket_live(w) && plug_live(w));
    eprintln!(
        "socket live {}, plug live {}: {live}",
        socket_live(h.world()),
        plug_live(h.world())
    );
    settle_frames(&mut h, CHAT_FADES);
    let centre = socket.as_vec3() + Vec3::splat(0.5);
    let (out, along) = (out.as_vec3(), along.as_vec3());
    for (name, from, to) in [
        (
            "03_shore_plug_low",
            centre - along * 3.5 + out * 1.0 + Vec3::Y * 1.0,
            centre - out * 0.5,
        ),
        (
            "03_shore_plug",
            centre - along * 6.0 + out * 2.6 + Vec3::Y * 2.4,
            centre + out * 0.6 - Vec3::Y * 0.2,
        ),
    ] {
        shoot(&mut h, name, from, to, Vec3::Y);
        eprintln!(
            "{name}: socket live {}, plug live {}",
            socket_live(h.world()),
            plug_live(h.world())
        );
    }

    // the multimeter on the plug, from the dock beside it
    camera_back_to_the_player(&mut h);
    let stand = socket - along.as_ivec3() * 2;
    h.command(&format!(
        "/tp {:.3} {:.3} {:.3}",
        stand.x as f32 + 0.513,
        stand.y as f32 + 0.013,
        stand.z as f32 + 0.513
    ));
    until(&mut h, 20, |w| {
        feet(w).distance(stand.as_vec3() + Vec3::new(0.5, 0.0, 0.5)) < 0.7
            && local_player(w).on_ground
    });
    h.press(KeyCode::Digit2);
    let plug_face = to_world(h.world(), id, plug.as_vec3() + Vec3::new(0.5, 0.5, 0.0));
    look_at(&mut h, plug_face);
    h.wait_for(&L::marker::<MeterCard>(), SERVER);
    settle_frames(&mut h, CHAT_FADES);
    let read = until(&mut h, 30, |w| reading(w, Some(id), plug).is_some());
    eprintln!(
        "the plug read: {read}, {:?}",
        reading(h.world(), Some(id), plug)
    );
    h.frames(10);
    h.snapshot("03_shore_plug_meter");
}

/// Not a check: on the Pâle's top face, a sealed room of glass on the regolith, an air
/// regenerator in it fed by solar panels outside through a battery in its wall; read with the
/// multimeter from in the room, then the room seen whole.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 cargo test --release -p client --lib e2e::power_aboard -- --ignored"]
fn an_air_regenerator_breathing_a_room_on_the_pale() {
    let mut h = enter_as(
        "RegenRoom",
        SEED,
        &space(),
        BiomeSet::Classic,
        RENDER,
        None,
        |player| {
            player.position = PALE_TOP;
            player.game_mode = GameMode::Creative;
            player.is_flying = false;
            give(player, 1, ItemId::Multimeter, 1);
        },
    );
    settle(&mut h);
    h.wait_until("the player on the Pâle", SERVER, |w| {
        local_player(w).on_ground
    });
    let at = feet(h.world()).floor().as_ivec3();
    let floor = at.y - 1;
    let (lo, hi) = (
        IVec3::new(at.x - 7, floor, at.z - 7),
        IVec3::new(at.x + 7, floor, at.z + 7),
    );
    let top = floor + 6;
    fill(&mut h, lo, hi, "space_regolith");
    fill(&mut h, lo.with_y(floor + 1), hi.with_y(top), "air");
    h.command(&format!(
        "/fill {} {} {} {} {} {} glass walls cuboid",
        lo.x,
        floor + 1,
        lo.z,
        hi.x,
        top - 1,
        hi.z
    ));
    // a roof of glass too: the sun of the Void lights the room
    fill(&mut h, lo.with_y(top), hi.with_y(top), "glass");
    // a battery in the south wall, five panels outside against it, then the regenerator in
    // front of it in the room, facing into it
    let regenerator = IVec3::new(at.x, floor + 1, hi.z - 1);
    let battery = regenerator + IVec3::Z;
    fill(&mut h, battery, battery, "battery");
    fill(
        &mut h,
        battery + IVec3::new(-2, 0, 1),
        battery + IVec3::new(2, 0, 1),
        "solar_panel",
    );
    settle_frames(&mut h, 2.0);
    fill(&mut h, regenerator, regenerator, "air_regenerator");
    let working = |w: &World| {
        w.resource::<ClientWorldMap>()
            .blocks
            .get_block(regenerator)
            .is_some_and(|block| {
                block.id == BlockId::AirRegenerator && block.level & state::WORKING != 0
            })
    };
    // the player near it, for the multimeter's card
    h.command(&format!(
        "/tp {:.3} {:.3} {:.3}",
        regenerator.x as f32 + 0.513,
        floor as f32 + 1.013,
        regenerator.z as f32 - 2.487
    ));
    let was = until(&mut h, 60, working);
    eprintln!("the regenerator working: {was}");
    settle_frames(&mut h, CHAT_FADES);
    // read with the multimeter first, the room still filling: full, the regenerator stops
    let target = regenerator.as_vec3() + Vec3::new(0.5, 0.5, 0.0);
    h.press(KeyCode::Digit2);
    look_at(&mut h, target);
    h.wait_for(&L::marker::<MeterCard>(), SERVER);
    let read = until(&mut h, 20, |w| {
        reading(w, None, regenerator) == Some(PowerStatus::Working)
    });
    eprintln!(
        "the regenerator read: {read}, {:?}",
        reading(h.world(), None, regenerator)
    );
    h.frames(5);
    h.snapshot("04_regenerator");
    // and the room around it, through the glass
    shoot(
        &mut h,
        "04_regenerator_room",
        target + Vec3::new(3.0, 1.3, -7.0),
        target,
        Vec3::Y,
    );
    eprintln!("the room: regenerator working {}", working(h.world()));
}
