//! Electricity as a client sees it (`docs/rfcs/electricity.md`): what the server tells of the
//! power networks (`PowerMsg`), the multimeter's card (`meter`), the rotors of the wind
//! turbines and the water wheels (`rotors`), the arcs of the Tesla coils (`arcs`), and the
//! overhead lines (`lines`).

pub mod arcs;
pub mod lines;
pub mod meter;
pub mod rotors;

use bevy::prelude::*;
use shared::features::{ids, FeatureCodec};
use shared::world::power::{PowerMsg, POWER_FEATURE};

use crate::features::feature_enabled;
use crate::network::IncomingFeatureMessage;
use crate::state::{GameSet, GameState};
use arcs::Arcs;
use meter::MeterReadings;

pub fn power_plugin(app: &mut App) {
    app.add_plugins((meter::meter_plugin, rotors::rotors_plugin))
        .init_resource::<Arcs>()
        .init_resource::<lines::DrawnLines>()
        .add_systems(OnExit(GameState::Game), (forget_arcs, lines::forget_lines))
        .add_systems(
            Update,
            (
                receive_power_messages
                    .after(GameSet::UiMode)
                    .run_if(feature_enabled(ids::ELECTRICITY)),
                arcs::age_arcs,
                lines::draw_lines.run_if(feature_enabled(ids::ELECTRICITY)),
            )
                .run_if(in_state(GameState::Game)),
        );
}

fn forget_arcs(mut arcs: ResMut<Arcs>) {
    arcs.0.clear();
}

/// Reads what the server tells of the power networks.
fn receive_power_messages(
    mut news: MessageReader<IncomingFeatureMessage>,
    time: Res<Time>,
    mut readings: ResMut<MeterReadings>,
    mut arcs: ResMut<Arcs>,
) {
    for IncomingFeatureMessage(msg) in news.read() {
        if msg.feature != POWER_FEATURE {
            continue;
        }
        match PowerMsg::decode(msg) {
            Ok(PowerMsg::Reading(reading)) => readings.record(reading, time.elapsed_secs_f64()),
            Ok(PowerMsg::Arc { from, to }) if from.is_finite() && to.is_finite() => {
                arcs.strike(from, to);
            }
            // The lines are taken as they come (`lines::receive_lines`); a client never gets a
            // probe
            Ok(other) => debug!("power message not handled: {other:?}"),
            Err(err) => debug!("{err}"),
        }
    }
}
