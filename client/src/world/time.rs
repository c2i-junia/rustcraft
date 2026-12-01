use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Resource, Serialize, Deserialize, Debug, Clone)]
pub struct ClientTime(pub u64);

/// Whether the time of day stands still on the server (`WorldRules::daylight_cycle` off,
/// `ServerToClientMessage::DayFrozen`): the clock does not move then.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DayStill(pub bool);

pub fn time_update_system(mut time: ResMut<ClientTime>, still: Option<Res<DayStill>>) {
    if still.is_some_and(|still| still.0) {
        return;
    }
    time.0 += 1;
    // NOTE: time should eventually be periodically synced with the server to avoid drift using a NTP-like protocol
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_stands_still_while_the_day_does() {
        let mut app = App::new();
        app.insert_resource(ClientTime(10))
            .add_systems(Update, time_update_system);
        app.update();
        assert_eq!(app.world().resource::<ClientTime>().0, 11);
        app.insert_resource(DayStill(true));
        app.update();
        assert_eq!(app.world().resource::<ClientTime>().0, 11);
        app.insert_resource(DayStill(false));
        app.update();
        assert_eq!(app.world().resource::<ClientTime>().0, 12);
    }
}
