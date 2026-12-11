//! Electricity as a client sees it (`docs/rfcs/electricity.md`): what the server tells of the
//! power networks (`PowerMsg`), and the multimeter's card (`meter`).

pub mod meter;

use bevy::prelude::*;
use shared::features::{ids, FeatureCodec};
use shared::world::power::{PowerMsg, POWER_FEATURE};

use crate::features::feature_enabled;
use crate::network::IncomingFeatureMessage;
use crate::state::{GameSet, GameState};
use meter::MeterReadings;

pub fn power_plugin(app: &mut App) {
    app.add_plugins(meter::meter_plugin).add_systems(
        Update,
        receive_power_messages
            .after(GameSet::UiMode)
            .run_if(in_state(GameState::Game))
            .run_if(feature_enabled(ids::ELECTRICITY)),
    );
}

/// Reads what the server tells of the power networks.
fn receive_power_messages(
    mut news: MessageReader<IncomingFeatureMessage>,
    time: Res<Time>,
    mut readings: ResMut<MeterReadings>,
) {
    for IncomingFeatureMessage(msg) in news.read() {
        if msg.feature != POWER_FEATURE {
            continue;
        }
        match PowerMsg::decode(msg) {
            Ok(PowerMsg::Reading(reading)) => readings.record(reading, time.elapsed_secs_f64()),
            // The lines and the arcs are drawn by later lots; a client never gets a probe
            Ok(other) => debug!("power message not handled: {other:?}"),
            Err(err) => debug!("{err}"),
        }
    }
}
