//! The client side of the modules and packs a world has on (`shared::ActiveFeatures`): the
//! registry of the optional client features (`ClientFeatureRegistry`), and the run conditions
//! that keep their systems off in a world where they are off (`feature_enabled`,
//! `in_game_with_feature`).
//!
//! The server sends `ActiveFeatures` as the player joins. Without it (in the tests, or before
//! the answer), every feature counts as on: the game as it was before the modules.
//!
//! A gated system is one that runs each frame; the cleanup of a feature on leaving the game
//! (`OnExit(GameState::Game)`) is never gated, so that what a feature left behind always goes.

use bevy::prelude::*;
use shared::features::ids;
use shared::ActiveFeatures;

use crate::state::GameState;

/// A run condition: the module or pack `id` is on in the world, or no world told which are.
pub fn feature_enabled(id: &'static str) -> impl Fn(Option<Res<ActiveFeatures>>) -> bool + Clone {
    move |features: Option<Res<ActiveFeatures>>| features.is_none_or(|f| f.is_enabled(id))
}

/// A run condition: the game is played, and the module or pack `id` is on in its world (or no
/// world told which are).
pub fn in_game_with_feature(
    id: &'static str,
) -> impl Fn(Res<State<GameState>>, Option<Res<ActiveFeatures>>) -> bool + Clone {
    move |state: Res<State<GameState>>, features: Option<Res<ActiveFeatures>>| {
        *state.get() == GameState::Game && features.is_none_or(|f| f.is_enabled(id))
    }
}

/// What an optional client feature is, for the lists of the menus and the logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientFeatureDescriptor {
    /// Its module or pack id (`shared::features::ids`).
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

/// An optional client feature: its descriptor, and the systems it adds to the app.
pub trait ClientFeature: Send + Sync + 'static {
    fn descriptor(&self) -> ClientFeatureDescriptor;
    fn build(&self, app: &mut App);
}

/// The optional client features, by the module or pack they draw.
#[derive(Resource, Default, Debug)]
pub struct ClientFeatureRegistry {
    features: Vec<ClientFeatureDescriptor>,
}

impl ClientFeatureRegistry {
    /// Adds `descriptor`, or replaces the one of the same id.
    pub fn register(&mut self, descriptor: ClientFeatureDescriptor) {
        match self.features.iter_mut().find(|f| f.id == descriptor.id) {
            Some(known) => *known = descriptor,
            None => self.features.push(descriptor),
        }
    }

    /// The features registered, in the order they were.
    pub fn all(&self) -> &[ClientFeatureDescriptor] {
        &self.features
    }

    /// Whether the feature `id` is registered and on in `active` (on when no world told which
    /// are).
    pub fn is_active(&self, id: &str, active: Option<&ActiveFeatures>) -> bool {
        self.features.iter().any(|f| f.id == id) && active.is_none_or(|f| f.is_enabled(id))
    }
}

/// The optional client features of the base game and of the Abyss pack.
pub const TIER_2_FEATURES: [ClientFeatureDescriptor; 8] = [
    ClientFeatureDescriptor {
        id: ids::MAGIC,
        label: "Magic",
        description: "The spell ring, its ink, and the effects of the spells",
    },
    ClientFeatureDescriptor {
        id: ids::PORTALS,
        label: "Portals",
        description: "The portals drawn, their cameras, and the shots that open them",
    },
    ClientFeatureDescriptor {
        id: ids::AIR_MOBILITY,
        label: "Air mobility",
        description: "The effects of the air moves: gliding, air jumps, rockets, dashes",
    },
    ClientFeatureDescriptor {
        id: ids::TRAVERSAL,
        label: "Traversal",
        description: "The grapple's chains, the zipline cables and their bounces",
    },
    ClientFeatureDescriptor {
        id: ids::GRAVITY,
        label: "Gravity",
        description: "The gravity crystals, their gems, motes and hum",
    },
    ClientFeatureDescriptor {
        id: ids::ABYSS,
        label: "The Abyss",
        description: "The veils, the sky under them, the flocks and the wind rivers",
    },
    ClientFeatureDescriptor {
        id: ids::COMBAT,
        label: "Combat",
        description: "The combat styles and their effects",
    },
    ClientFeatureDescriptor {
        id: ids::MINIGAMES,
        label: "Mini-games",
        description: "The mini-games of the network and their screens",
    },
];

/// Fills the registry of the client features.
pub fn client_features_plugin(app: &mut App) {
    let mut registry = ClientFeatureRegistry::default();
    for descriptor in TIER_2_FEATURES {
        registry.register(descriptor);
    }
    app.insert_resource(registry);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn condition_in(state: GameState, features: Option<ActiveFeatures>, id: &'static str) -> bool {
        let mut world = World::new();
        world.insert_resource(State::new(state));
        if let Some(features) = features {
            world.insert_resource(features);
        }
        world.run_system_once(in_game_with_feature(id)).unwrap()
    }

    fn without(id: &str) -> ActiveFeatures {
        let mut features = ActiveFeatures::all_default();
        features.enabled_modules.remove(id);
        features
    }

    #[test]
    fn every_tier_2_client_feature_is_registered() {
        let mut app = App::new();
        app.add_plugins(client_features_plugin);
        let registry = app.world().resource::<ClientFeatureRegistry>();
        let ids: Vec<&str> = registry.all().iter().map(|f| f.id).collect();
        assert_eq!(
            ids,
            [
                ids::MAGIC,
                ids::PORTALS,
                ids::AIR_MOBILITY,
                ids::TRAVERSAL,
                ids::GRAVITY,
                ids::ABYSS,
                ids::COMBAT,
                ids::MINIGAMES,
            ]
        );
        for id in ids {
            assert!(registry.is_active(id, None), "{id}");
            assert!(registry.is_active(id, Some(&ActiveFeatures::all_default())));
            assert!(!registry.is_active(id, Some(&without(id))), "{id}");
        }
        assert!(!registry.is_active("unknown", None));
    }

    #[test]
    fn registering_an_id_again_replaces_it() {
        let mut registry = ClientFeatureRegistry::default();
        registry.register(TIER_2_FEATURES[0]);
        registry.register(ClientFeatureDescriptor {
            label: "Spells",
            ..TIER_2_FEATURES[0]
        });
        assert_eq!(registry.all().len(), 1);
        assert_eq!(registry.all()[0].label, "Spells");
    }

    #[test]
    fn in_game_with_a_feature_on_or_untold_the_condition_holds() {
        assert!(condition_in(GameState::Game, None, ids::MAGIC));
        assert!(condition_in(
            GameState::Game,
            Some(ActiveFeatures::all_default()),
            ids::MAGIC
        ));
    }

    #[test]
    fn out_of_the_game_the_condition_fails() {
        assert!(!condition_in(GameState::Menu, None, ids::MAGIC));
        assert!(!condition_in(
            GameState::PreGameLoading,
            Some(ActiveFeatures::all_default()),
            ids::MAGIC
        ));
    }

    #[test]
    fn with_the_feature_off_the_condition_fails() {
        assert!(!condition_in(
            GameState::Game,
            Some(without(ids::PORTALS)),
            ids::PORTALS
        ));
        // the others stay on
        assert!(condition_in(
            GameState::Game,
            Some(without(ids::PORTALS)),
            ids::MAGIC
        ));
    }

    #[test]
    fn feature_enabled_holds_without_active_features() {
        let mut world = World::new();
        assert!(world.run_system_once(feature_enabled(ids::ABYSS)).unwrap());
        world.insert_resource(without(ids::ABYSS));
        assert!(!world.run_system_once(feature_enabled(ids::ABYSS)).unwrap());
    }
}
