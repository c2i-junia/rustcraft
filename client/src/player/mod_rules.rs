//! What a mod of the server asks of the local player that the prediction must know, so that it
//! acts as the server will: the boxes the player may build in
//! (`ServerToClientMessage::BuildZones`), and the items a mod uses on a right click
//! (`ModNames::used_items`), which place and use nothing.

use bevy::prelude::*;
use shared::players::Player;

use super::CurrentPlayerMarker;
use crate::ui::hud::chat_completion::ModCommands;

/// The boxes the local player may build in, as the server last sent them: `None` anywhere.
#[derive(Resource, Debug, Default)]
pub struct ModBuildZones(pub Option<Vec<(IVec3, IVec3)>>);

/// Forgets the boxes of an earlier session.
pub fn forget_build_zones(mut zones: ResMut<ModBuildZones>) {
    zones.0 = None;
}

/// Gives the local player the boxes and the items of the mods, before the frame is simulated.
pub fn apply_mod_rules(
    zones: Res<ModBuildZones>,
    mod_commands: Option<Res<ModCommands>>,
    mut players: Query<&mut Player, With<CurrentPlayerMarker>>,
) {
    let items = mod_commands
        .as_ref()
        .map_or(&[][..], |names| &names.0.used_items[..]);
    for mut player in &mut players {
        if player.build_zones != zones.0 {
            player.build_zones = zones.0.clone();
        }
        if player.scripted_items != items {
            player.scripted_items = items.to_vec();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::commands::ModNames;
    use shared::world::ItemId;

    #[test]
    fn the_local_player_takes_the_zones_and_the_items_of_the_mods() {
        let mut app = App::new();
        app.init_resource::<ModBuildZones>()
            .add_systems(Update, apply_mod_rules);
        let player = app
            .world_mut()
            .spawn((Player::default(), CurrentPlayerMarker {}))
            .id();
        let zones = vec![(IVec3::ZERO, IVec3::splat(4))];
        app.world_mut().resource_mut::<ModBuildZones>().0 = Some(zones.clone());
        let item = ItemId::Stick;
        app.world_mut().insert_resource(ModCommands(ModNames {
            used_items: vec![item],
            ..default()
        }));
        app.update();
        let local = app.world().get::<Player>(player).unwrap();
        assert_eq!(local.build_zones, Some(zones));
        assert_eq!(local.scripted_items, [item]);

        app.world_mut().resource_mut::<ModBuildZones>().0 = None;
        app.world_mut().remove_resource::<ModCommands>();
        app.update();
        let local = app.world().get::<Player>(player).unwrap();
        assert_eq!(local.build_zones, None);
        assert!(local.scripted_items.is_empty());
    }
}
