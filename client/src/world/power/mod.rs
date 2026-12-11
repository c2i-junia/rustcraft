//! Electricity as a client sees it (`docs/rfcs/electricity.md`): what the server tells of the
//! power networks (`PowerMsg`), the multimeter's card (`meter`), the rotors of the wind
//! turbines and the water wheels (`rotors`), the arcs of the Tesla coils (`arcs`), heard as they
//! are drawn, the overhead lines (`lines`), the smoke, dust and sparks of the busy devices
//! (`effects`), and the hum of the machines and the swish of the blades (`sound`).

pub mod arcs;
pub mod effects;
pub mod lines;
pub mod meter;
pub mod rotors;
pub mod sound;

use bevy::prelude::*;
use shared::features::{ids, FeatureCodec};
use shared::world::power::{PowerMsg, POWER_FEATURE};

use crate::audio::PlayNamedSound;
use crate::features::feature_enabled;
use crate::network::IncomingFeatureMessage;
use crate::state::{GameSet, GameState};
use arcs::Arcs;
use effects::NearBusy;
use meter::MeterReadings;

pub fn power_plugin(app: &mut App) {
    app.add_plugins((
        meter::meter_plugin,
        rotors::rotors_plugin,
        sound::sound_plugin,
    ))
    .init_resource::<Arcs>()
    .init_resource::<lines::DrawnLines>()
    .init_resource::<NearBusy>()
    .add_systems(
        OnExit(GameState::Game),
        (forget_arcs, lines::forget_lines, forget_busy),
    )
    .add_systems(
        Update,
        (
            receive_power_messages
                .after(GameSet::UiMode)
                .run_if(feature_enabled(ids::ELECTRICITY)),
            arcs::age_arcs,
            lines::draw_lines.run_if(feature_enabled(ids::ELECTRICITY)),
            (effects::find_busy, effects::throw_particles)
                .chain()
                .after(GameSet::Camera)
                .run_if(feature_enabled(ids::ELECTRICITY)),
        )
            .run_if(in_state(GameState::Game)),
    );
}

fn forget_arcs(mut arcs: ResMut<Arcs>) {
    arcs.0.clear();
}

fn forget_busy(mut near: ResMut<NearBusy>) {
    near.0.clear();
}

/// Reads what the server tells of the power networks.
fn receive_power_messages(
    mut news: MessageReader<IncomingFeatureMessage>,
    time: Res<Time>,
    mut readings: ResMut<MeterReadings>,
    mut arcs: ResMut<Arcs>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    for IncomingFeatureMessage(msg) in news.read() {
        if msg.feature != POWER_FEATURE {
            continue;
        }
        match PowerMsg::decode(msg) {
            Ok(PowerMsg::Reading(reading)) => readings.record(reading, time.elapsed_secs_f64()),
            Ok(PowerMsg::Arc { from, to }) if from.is_finite() && to.is_finite() => {
                arcs.strike(from, to);
                sounds.write(PlayNamedSound {
                    name: sound::ZAP_SOUND.to_string(),
                    at: Some(from),
                    volume: sound::ZAP_VOLUME,
                    pitch: None,
                });
            }
            // The lines are taken as they come (`lines::receive_lines`); a client never gets a
            // probe
            Ok(other) => debug!("power message not handled: {other:?}"),
            Err(err) => debug!("{err}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server tells a coil's strike: its arc is drawn, and heard from the coil.
    #[test]
    fn an_arc_told_is_drawn_and_heard_from_its_coil() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<IncomingFeatureMessage>()
            .add_message::<PlayNamedSound>()
            .init_resource::<MeterReadings>()
            .init_resource::<Arcs>()
            .add_systems(Update, receive_power_messages);
        let (from, to) = (Vec3::new(0.5, 70.9, 0.5), Vec3::new(4.0, 69.0, -2.0));
        let arc = PowerMsg::Arc { from, to }.encode().unwrap();
        app.world_mut().write_message(IncomingFeatureMessage(arc));
        app.update();

        assert_eq!(app.world().resource::<Arcs>().0.len(), 1);
        let heard: Vec<PlayNamedSound> = app
            .world()
            .resource::<Messages<PlayNamedSound>>()
            .iter_current_update_messages()
            .cloned()
            .collect();
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0].name, sound::ZAP_SOUND);
        assert_eq!(heard[0].at, Some(from));
    }
}
