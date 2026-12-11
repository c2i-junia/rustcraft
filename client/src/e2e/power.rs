//! Electricity through the integrated server: a device placed like a player does, read with the
//! multimeter; a wind turbine's rotor drawn; and the whole chain, a generator given coal through
//! its dialog, whose cables the client sees go live and whose battery its multimeter reads fill.

use bevy::input::keyboard::KeyCode;
use bevy::prelude::*;
use shared::players::Player;
use shared::world::power::state;
use shared::world::{BlockData, BlockId, ItemId};

use super::game::{enter_world, hold_click, place_ahead, slot};
use super::harness::{SCREEN, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::GENERATOR_TITLE;
use crate::world::power::meter::{MeterCard, MeterReadings};
use crate::world::power::rotors::RotorTurning;
use crate::world::ClientWorldMap;

/// A command of the probe's mod (`GameFolder::with_probe`): clears a box north of its author over
/// a stone floor, and lays there, 3 blocks north of its feet and at their height, a row from
/// west to east: a combustion generator, three power cables and a battery.
const PLANT: &str = "/probe fill -3 0 -5 3 3 -1 air -3 -1 -5 3 -1 -1 stone \
                     -2 0 -3 -2 0 -3 combustion_generator -1 0 -3 1 0 -3 power_cable \
                     2 0 -3 2 0 -3 battery";

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_multimeter_aimed_at_a_battery_shows_its_card() {
    let folder = GameFolder::new().with_world("Grid").with_items(
        "Grid",
        "Tester",
        &[(0, ItemId::Battery, 1), (1, ItemId::Multimeter, 1)],
    );
    let mut h = enter_world(folder, "Grid");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 1) == Some((ItemId::Multimeter, 1))
    });
    // A battery, a network of its own
    place_ahead(&mut h);
    assert!(
        !h.is_visible(&L::marker::<MeterCard>()),
        "no card without the multimeter"
    );

    h.press(KeyCode::Digit2);
    h.wait_for(&L::marker::<MeterCard>(), SERVER);
    // The reading comes, with the battery's network
    h.wait_for(
        &L::lang("power.card.network").within(L::marker::<MeterCard>()),
        SERVER,
    );
    h.frames(2);
    h.assert_layout_sane();
    h.snapshot("multimeter_card");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_wind_turbine_placed_gets_its_rotor() {
    let folder = GameFolder::new().with_world("Mill").with_items(
        "Mill",
        "Tester",
        &[(0, ItemId::WindTurbine, 1)],
    );
    let mut h = enter_world(folder, "Mill");
    h.wait_until("the saved inventory", SERVER, |w| {
        slot(w, 0) == Some((ItemId::WindTurbine, 1))
    });
    let at = place_ahead(&mut h);
    h.wait_until("its rotor", SERVER, |w| {
        w.try_query::<&RotorTurning>()
            .is_some_and(|mut rotors| rotors.iter(w).any(|turning| turning.rotor.at == at))
    });
}

/// The block at `at`, as the client knows it.
fn block_at(w: &World, at: IVec3) -> Option<BlockData> {
    w.resource::<ClientWorldMap>().blocks.get_block(at).copied()
}

fn feet(w: &World) -> IVec3 {
    let mut players = w
        .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().position.floor().as_ivec3()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn coal_put_in_a_generator_makes_its_cables_live_and_fills_its_battery() {
    let folder = GameFolder::new()
        .with_peaceful_world("Plant")
        .with_items(
            "Plant",
            "Tester",
            &[(1, ItemId::Multimeter, 1), (9, ItemId::Coal, 8)],
        )
        .with_probe();
    let mut h = enter_world(folder, "Plant");
    h.wait_until("the coal", SERVER, |w| {
        slot(w, 9) == Some((ItemId::Coal, 8))
    });
    h.wait_until("the player on the ground", SERVER, |w| {
        let mut players = w
            .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
            .unwrap();
        players.single(w).is_ok_and(|player| player.on_ground)
    });
    let feet = feet(h.world());
    h.command(PLANT);
    let generator = feet + IVec3::new(-2, 0, -3);
    let cables: Vec<IVec3> = (-1..=1).map(|x| feet + IVec3::new(x, 0, -3)).collect();
    let battery = feet + IVec3::new(2, 0, -3);
    h.wait_until("the row of the plant", SERVER, |w| {
        let id = |at| block_at(w, at).map(|block| block.id);
        id(generator) == Some(BlockId::CombustionGenerator)
            && cables.iter().all(|&at| id(at) == Some(BlockId::PowerCable))
            && id(battery) == Some(BlockId::Battery)
    });
    let level = |w: &World, at: IVec3| block_at(w, at).map_or(0, |block| block.level);
    assert!(cables
        .iter()
        .all(|&at| level(h.world(), at) & state::LIVE == 0));
    assert_eq!(level(h.world(), battery) & state::BARS, 0);

    // The coal shift-clicked from the generator's dialog goes to its fuel: it burns
    h.aim_at(generator.as_vec3() + Vec3::new(0.5, 0.5, 1.0), generator);
    hold_click(&mut h, &L::marker::<Hotbar>(), MouseButton::Right, 1);
    h.wait_for(&L::lang(GENERATOR_TITLE), SCREEN);
    h.key_down(KeyCode::ShiftLeft);
    h.click(&L::cell(9));
    h.key_up(KeyCode::ShiftLeft);
    h.wait_until("the generator lit", SERVER, |w| {
        block_at(w, generator).is_some_and(|block| block.id == BlockId::LitCombustionGenerator)
    });
    h.press(KeyCode::KeyE);
    assert!(!h.is_visible(&L::lang(GENERATOR_TITLE)));

    // Its cables go live, and the multimeter aimed at its battery reads it filling, whatever
    // it holds when full
    h.wait_until("the cables live", SERVER, |w| {
        cables.iter().all(|&at| level(w, at) & state::LIVE != 0)
    });
    h.aim_at(battery.as_vec3() + Vec3::new(0.5, 0.5, 1.0), battery);
    h.press(KeyCode::Digit2);
    h.wait_for(&L::marker::<MeterCard>(), SERVER);
    let stored = |w: &World| {
        w.resource::<MeterReadings>()
            .last
            .as_ref()
            .filter(|(reading, _)| reading.at == battery)
            .map(|(reading, _)| reading.device.stored)
    };
    h.wait_until("a reading of the battery", SERVER, |w| stored(w).is_some());
    let first = stored(h.world()).unwrap();
    h.wait_until("the battery filling", SERVER, |w| {
        stored(w).is_some_and(|now| now > first)
    });
    h.frames(2);
    h.snapshot("generator_cables_battery");
}
