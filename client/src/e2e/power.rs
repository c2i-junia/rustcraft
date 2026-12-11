//! Electricity through the integrated server: a device placed like a player does, read with the
//! multimeter, and a wind turbine's rotor drawn.

use bevy::input::keyboard::KeyCode;
use shared::world::ItemId;

use super::game::{enter_world, place_ahead, slot};
use super::harness::SERVER;
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::world::power::meter::MeterCard;
use crate::world::power::rotors::RotorTurning;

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
