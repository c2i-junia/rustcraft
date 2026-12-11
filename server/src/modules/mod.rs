//! The server's feature modules (`ServerModule`): each holds the systems of one feature of the
//! game as sets (`FeatureSet`), gated by the official module of `shared::features` that turns it
//! on, and may handle the messages of its feature (`ClientToServerMessage::Feature`).
//!
//! `register_server_modules` registers them all at once when the server starts: their gates,
//! what is on (`ServerModuleRegistry`), and the routing of the feature messages
//! (`FeatureMessageRouter`).

use std::sync::Arc;

use bevy::prelude::*;
use shared::features::{feature_enabled, ids};
use shared::messages::FeatureMessage;
use shared::ActiveFeatures;

use crate::network::dispatcher::FeatureSet;

/// A feature of the server: its systems, its gate and the messages it handles.
pub trait ServerModule: Send + Sync + 'static {
    /// The module's id, unique among the server's modules.
    fn id(&self) -> &'static str;
    /// The ids of the modules this one needs: it is off when one of them is.
    fn depends_on(&self) -> &'static [&'static str] {
        &[]
    }
    /// The official module that turns this one on (`shared::features::ids`); none for a module
    /// always on.
    fn feature(&self) -> Option<&'static str> {
        None
    }
    /// The sets of the systems the module holds (`FeatureSet`).
    fn sets(&self) -> &'static [FeatureSet] {
        &[]
    }
    /// Sets the module up in the server's app: at least the gates of its sets.
    fn build(&self, app: &mut App);
    /// Handles a message of a feature from the client `_client_id`: whether it was the module's.
    fn handle_feature_message(
        &self,
        _client_id: u64,
        _msg: &FeatureMessage,
        _world: &mut World,
    ) -> bool {
        false
    }
}

/// Gives each of `sets` the condition that `feature` is on: the sets of a module always on are
/// left as they are.
pub fn gate_sets(app: &mut App, sets: &[FeatureSet], feature: Option<&'static str>) {
    let Some(feature) = feature else {
        return;
    };
    for set in sets {
        app.configure_sets(FixedUpdate, set.clone().run_if(feature_enabled(feature)));
    }
}

/// Declares an official module of the server: its id, its official module, its sets and the
/// modules it needs. Its `build` gates its sets.
macro_rules! official_module {
    (
        $(#[$doc:meta])*
        $name:ident {
            id: $id:literal,
            feature: $feature:expr,
            sets: [$($set:ident),* $(,)?],
            depends_on: [$($dep:literal),* $(,)?] $(,)?
        }
    ) => {
        $(#[$doc])*
        pub struct $name;

        impl ServerModule for $name {
            fn id(&self) -> &'static str {
                $id
            }
            fn depends_on(&self) -> &'static [&'static str] {
                &[$($dep),*]
            }
            fn feature(&self) -> Option<&'static str> {
                $feature
            }
            fn sets(&self) -> &'static [FeatureSet] {
                &[$(FeatureSet::$set),*]
            }
            fn build(&self, app: &mut App) {
                gate_sets(app, self.sets(), self.feature());
            }
        }
    };
}

official_module! {
    /// Breath, burning, status effects and hunger.
    SurvivalModule {
        id: "survival",
        feature: Some(ids::SURVIVAL),
        sets: [Survival],
        depends_on: [],
    }
}
official_module! {
    /// The wizard spells and the ether runes.
    SpellsModule {
        id: "spells",
        feature: Some(ids::MAGIC),
        sets: [Spells, Ether],
        depends_on: [],
    }
}
official_module! {
    /// The boss.
    BossModule {
        id: "boss",
        feature: Some(ids::BOSSES),
        sets: [Boss],
        depends_on: [],
    }
}
official_module! {
    /// The guardians of the descent.
    GuardiansModule {
        id: "guardians",
        feature: Some(ids::BOSSES),
        sets: [Guardians],
        depends_on: [],
    }
}
official_module! {
    /// The villagers, their villages and the order boards.
    VillagesModule {
        id: "villages",
        feature: Some(ids::VILLAGES),
        sets: [Villages, Orders],
        depends_on: [],
    }
}
official_module! {
    /// The portals.
    PortalsModule {
        id: "portals",
        feature: Some(ids::PORTALS),
        sets: [Portals],
        depends_on: [],
    }
}
official_module! {
    /// The ziplines (the grapples, the ice axes and the rift pearls are moves, held by the
    /// rules: `ActiveFeatures::apply_module_gates_to_rules`).
    TraversalModule {
        id: "traversal",
        feature: Some(ids::TRAVERSAL),
        sets: [Ziplines],
        depends_on: [],
    }
}
official_module! {
    /// The signals, the funnels and conveyors, and the TNT.
    EngineeringModule {
        id: "engineering",
        feature: Some(ids::ENGINEERING),
        sets: [Signal, Logistics, Tnt],
        depends_on: [],
    }
}
official_module! {
    /// Teams, strikes, the boxes the blows are judged on, and the training dummies.
    CombatModule {
        id: "combat",
        feature: Some(ids::COMBAT),
        sets: [Combat],
        depends_on: [],
    }
}
official_module! {
    /// The bots, always on.
    BotsModule {
        id: "bots",
        feature: None,
        sets: [Bots],
        depends_on: [],
    }
}
official_module! {
    /// The ghosts of the runs, always on.
    GhostsModule {
        id: "ghosts",
        feature: None,
        sets: [Ghosts],
        depends_on: [],
    }
}

official_module! {
    /// The sealed rooms and their air, the air generators and the pumps
    /// (`crate::world::rooms`); breathing in the vacuum is the rule `vacuum`'s.
    SpaceLivingModule {
        id: "space_living",
        feature: Some(ids::SPACE_LIVING),
        sets: [Rooms],
        depends_on: [],
    }
}

official_module! {
    /// The natural disasters an operator unleashes with `/disaster`.
    DisastersModule {
        id: "disasters",
        feature: Some(ids::DISASTERS),
        sets: [Disasters],
        depends_on: [],
    }
}

/// Every official module of the server, each after the modules it needs.
pub fn official_modules() -> Vec<Arc<dyn ServerModule>> {
    vec![
        Arc::new(SurvivalModule),
        Arc::new(SpellsModule),
        Arc::new(BossModule),
        Arc::new(GuardiansModule),
        Arc::new(VillagesModule),
        Arc::new(PortalsModule),
        Arc::new(TraversalModule),
        Arc::new(EngineeringModule),
        Arc::new(CombatModule),
        Arc::new(BotsModule),
        Arc::new(GhostsModule),
        Arc::new(DisastersModule),
        Arc::new(SpaceLivingModule),
        Arc::new(crate::photos::PhotosModule),
        Arc::new(crate::world_edit::WorldEditModule),
        Arc::new(crate::world::power::PowerModule),
        Arc::new(crate::agent::AgentModule),
    ]
}

/// Builds every official module in `app`: the gates of their sets.
pub fn build_official_modules(app: &mut App) {
    for module in official_modules() {
        module.build(app);
    }
}

/// Registers the official modules in the server's app: builds them, and keeps what is on with
/// `features` (`ServerModuleRegistry`) and the routing of their messages
/// (`FeatureMessageRouter`).
pub fn register_server_modules(app: &mut App, features: &ActiveFeatures) {
    // the gates of the feature sets, built by each module
    crate::network::dispatcher::gate_features(app);
    let modules = official_modules();
    app.insert_resource(ServerModuleRegistry::new(&modules, Some(features)))
        .insert_resource(FeatureMessageRouter::new(modules));
}

/// Whether `module` is on with `features` (everything when there are none): its official module
/// is, and so are the modules of `modules` it needs. A module it needs and that is not in
/// `modules` turns it off.
fn module_enabled(
    modules: &[Arc<dyn ServerModule>],
    module: &dyn ServerModule,
    features: Option<&ActiveFeatures>,
) -> bool {
    // a cycle of dependencies cannot go deeper than the modules there are
    fn on(
        modules: &[Arc<dyn ServerModule>],
        module: &dyn ServerModule,
        features: Option<&ActiveFeatures>,
        depth: usize,
    ) -> bool {
        if depth > modules.len() {
            return false;
        }
        let feature_on = module
            .feature()
            .is_none_or(|id| features.is_none_or(|features| features.is_enabled(id)));
        feature_on
            && module.depends_on().iter().all(|dep| {
                modules
                    .iter()
                    .find(|other| other.id() == *dep)
                    .is_some_and(|other| on(modules, other.as_ref(), features, depth + 1))
            })
    }
    on(modules, module, features, 0)
}

/// A module the server registered, and whether it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInfo {
    pub id: &'static str,
    pub feature: Option<&'static str>,
    pub depends_on: &'static [&'static str],
    pub enabled: bool,
}

/// The modules of the server, in their order, and which are on in the world it runs.
#[derive(Resource, Clone, Debug, Default)]
pub struct ServerModuleRegistry {
    modules: Vec<ModuleInfo>,
}

impl ServerModuleRegistry {
    pub fn new(modules: &[Arc<dyn ServerModule>], features: Option<&ActiveFeatures>) -> Self {
        Self {
            modules: modules
                .iter()
                .map(|module| {
                    for dep in module.depends_on() {
                        if !modules.iter().any(|other| other.id() == *dep) {
                            warn!(
                                "The server module {} needs {dep}, which is not registered: it is off",
                                module.id()
                            );
                        }
                    }
                    ModuleInfo {
                        id: module.id(),
                        feature: module.feature(),
                        depends_on: module.depends_on(),
                        enabled: module_enabled(modules, module.as_ref(), features),
                    }
                })
                .collect(),
        }
    }

    pub fn modules(&self) -> &[ModuleInfo] {
        &self.modules
    }

    pub fn get(&self, id: &str) -> Option<&ModuleInfo> {
        self.modules.iter().find(|module| module.id == id)
    }

    /// Whether the module `id` is registered and on.
    pub fn is_enabled(&self, id: &str) -> bool {
        self.get(id).is_some_and(|module| module.enabled)
    }
}

/// Hands each message of a feature from a client (`ClientToServerMessage::Feature`) to the
/// modules on, in their order, until one handles it.
#[derive(Resource, Clone, Default)]
pub struct FeatureMessageRouter {
    modules: Vec<Arc<dyn ServerModule>>,
}

impl FeatureMessageRouter {
    pub fn new(modules: Vec<Arc<dyn ServerModule>>) -> Self {
        Self { modules }
    }

    /// Routes `msg` from `client_id` to the modules of the world's router that are on with its
    /// `ActiveFeatures` (everything when it keeps none): whether one handled it. A message no
    /// module on handles is dropped.
    pub fn route(world: &mut World, client_id: u64, msg: &FeatureMessage) -> bool {
        let Some(modules) = world
            .get_resource::<FeatureMessageRouter>()
            .map(|router| router.modules.clone())
        else {
            debug!(
                "Dropping the {} message of client {client_id}: no feature module is registered",
                msg.feature
            );
            return false;
        };
        for module in &modules {
            let enabled = module_enabled(
                &modules,
                module.as_ref(),
                world.get_resource::<ActiveFeatures>(),
            );
            if enabled && module.handle_feature_message(client_id, msg, world) {
                return true;
            }
        }
        debug!(
            "Dropping the {} message (version {}) of client {client_id}: no module on handles it",
            msg.feature, msg.version
        );
        false
    }
}

/// Routes `msg` from `client_id` once the commands apply, with the whole world at hand
/// (`FeatureMessageRouter::route`).
pub fn queue_feature_message(commands: &mut Commands, client_id: u64, msg: FeatureMessage) {
    commands.queue(move |world: &mut World| {
        FeatureMessageRouter::route(world, client_id, &msg);
    });
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use shared::messages::ClientToServerMessage;

    use super::*;
    use crate::network::dispatcher::FEATURE_MODULES;

    fn core_only() -> ActiveFeatures {
        ActiveFeatures {
            enabled_modules: [ids::CORE.to_string()].into(),
            enabled_packs: Vec::new(),
            ..ActiveFeatures::all_default()
        }
    }

    #[test]
    fn the_registry_holds_every_official_module() {
        let modules = official_modules();
        let registry = ServerModuleRegistry::new(&modules, Some(&ActiveFeatures::all_default()));
        // each official module once, in the order of `official_modules`
        let ids: Vec<&str> = registry.modules().iter().map(|module| module.id).collect();
        let official: Vec<&str> = modules.iter().map(|module| module.id()).collect();
        assert_eq!(ids, official);
        let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "two modules share an id: {ids:?}");
        assert!(registry.modules().iter().all(|module| module.enabled));
        // each official module of the server is gated by an official module of the game
        for module in registry.modules() {
            if let Some(feature) = module.feature {
                assert!(
                    shared::features::OFFICIAL_MODULES.contains(&feature),
                    "{}",
                    module.id
                );
            }
            for dep in module.depends_on {
                assert!(registry.get(dep).is_some(), "{} needs {dep}", module.id);
            }
        }
        // a server that keeps no features has everything on
        let registry = ServerModuleRegistry::new(&modules, None);
        assert!(registry.modules().iter().all(|module| module.enabled));
    }

    #[test]
    fn the_registry_follows_the_features_of_the_world() {
        let registry = ServerModuleRegistry::new(&official_modules(), Some(&core_only()));
        for module in registry.modules() {
            assert_eq!(module.enabled, module.feature.is_none(), "{}", module.id);
        }
        assert!(registry.is_enabled("bots") && registry.is_enabled("ghosts"));
        assert!(!registry.is_enabled("spells") && !registry.is_enabled("unknown"));

        let mut features = ActiveFeatures::all_default();
        features.enabled_modules.remove(ids::BOSSES);
        let registry = ServerModuleRegistry::new(&official_modules(), Some(&features));
        assert!(!registry.is_enabled("boss") && !registry.is_enabled("guardians"));
        assert!(registry.is_enabled("spells") && registry.is_enabled("villages"));
    }

    /// The modules gate exactly the sets the dispatcher lists (`FEATURE_MODULES`).
    #[test]
    fn the_modules_gate_the_feature_sets_of_the_dispatcher() {
        let mut gated: Vec<(FeatureSet, &str)> = official_modules()
            .iter()
            .filter_map(|module| module.feature().map(|feature| (module, feature)))
            .flat_map(|(module, feature)| {
                module.sets().iter().map(move |set| (set.clone(), feature))
            })
            .collect();
        assert_eq!(gated.len(), FEATURE_MODULES.len(), "{gated:?}");
        for entry in FEATURE_MODULES {
            let index = gated
                .iter()
                .position(|gate| *gate == entry)
                .unwrap_or_else(|| panic!("{entry:?} is gated by no module"));
            gated.remove(index);
        }
    }

    /// The modules each call of `handle_feature_message` reached, with its client.
    #[derive(Resource, Default)]
    struct Calls(Vec<(&'static str, u64)>);

    /// A module that handles the messages of the feature named as its id.
    struct Recorder {
        id: &'static str,
        feature: Option<&'static str>,
        depends_on: &'static [&'static str],
    }

    impl ServerModule for Recorder {
        fn id(&self) -> &'static str {
            self.id
        }
        fn depends_on(&self) -> &'static [&'static str] {
            self.depends_on
        }
        fn feature(&self) -> Option<&'static str> {
            self.feature
        }
        fn build(&self, _app: &mut App) {}
        fn handle_feature_message(
            &self,
            client_id: u64,
            msg: &FeatureMessage,
            world: &mut World,
        ) -> bool {
            world
                .get_resource_or_insert_with(Calls::default)
                .0
                .push((self.id, client_id));
            msg.feature == self.id
        }
    }

    fn message(feature: &str) -> FeatureMessage {
        FeatureMessage {
            feature: feature.to_string(),
            version: 1,
            payload: vec![1, 2, 3],
        }
    }

    /// A world whose router has a magic module, a survival module and a module needing the
    /// magic one, with `features`.
    fn routed_world(features: Option<ActiveFeatures>) -> World {
        let mut world = World::new();
        world.insert_resource(FeatureMessageRouter::new(vec![
            Arc::new(Recorder {
                id: "magic",
                feature: Some(ids::MAGIC),
                depends_on: &[],
            }),
            Arc::new(Recorder {
                id: "survival",
                feature: Some(ids::SURVIVAL),
                depends_on: &[],
            }),
            Arc::new(Recorder {
                id: "runes",
                feature: None,
                depends_on: &["magic"],
            }),
        ]));
        world.init_resource::<Calls>();
        if let Some(features) = features {
            world.insert_resource(features);
        }
        world
    }

    /// Sends `msg` as a client does, through the wire, and routes it as the dispatcher does.
    fn send(world: &mut World, client_id: u64, msg: FeatureMessage) {
        let wire = shared::game_message_to_payload(ClientToServerMessage::Feature(msg));
        let ClientToServerMessage::Feature(msg) =
            shared::payload_to_game_message::<ClientToServerMessage>(&wire).unwrap()
        else {
            panic!("a feature message");
        };
        world
            .run_system_once(move |mut commands: Commands| {
                queue_feature_message(&mut commands, client_id, msg.clone());
            })
            .unwrap();
    }

    fn calls(world: &mut World) -> Vec<(&'static str, u64)> {
        std::mem::take(&mut world.resource_mut::<Calls>().0)
    }

    #[test]
    fn a_feature_message_goes_to_the_module_that_handles_it() {
        for features in [Some(ActiveFeatures::all_default()), None] {
            let mut world = routed_world(features);
            send(&mut world, 7, message("survival"));
            // the modules before it are asked first, those after it not at all
            assert_eq!(calls(&mut world), [("magic", 7), ("survival", 7)]);
            send(&mut world, 8, message("runes"));
            assert_eq!(
                calls(&mut world),
                [("magic", 8), ("survival", 8), ("runes", 8)]
            );
            // a message no module handles is asked of each, and dropped
            send(&mut world, 9, message("nobody"));
            assert_eq!(calls(&mut world).len(), 3);
        }
    }

    #[test]
    fn a_feature_message_never_reaches_a_module_off() {
        let mut without_magic = ActiveFeatures::all_default();
        without_magic.enabled_modules.remove(ids::MAGIC);
        let mut world = routed_world(Some(without_magic));
        send(&mut world, 7, message("magic"));
        // neither the magic module nor the one needing it is asked
        assert_eq!(calls(&mut world), [("survival", 7)]);
        send(&mut world, 7, message("runes"));
        assert_eq!(calls(&mut world), [("survival", 7)]);
        send(&mut world, 7, message("survival"));
        assert_eq!(calls(&mut world), [("survival", 7)]);

        let mut world = routed_world(Some(core_only()));
        send(&mut world, 7, message("survival"));
        assert!(calls(&mut world).is_empty());

        // the features of the world are read when the message comes
        world.insert_resource(ActiveFeatures::all_default());
        send(&mut world, 7, message("survival"));
        assert_eq!(calls(&mut world), [("magic", 7), ("survival", 7)]);
    }

    #[test]
    fn a_feature_message_without_a_router_is_dropped() {
        let mut world = World::new();
        assert!(!FeatureMessageRouter::route(
            &mut world,
            7,
            &message("magic")
        ));
    }

    #[test]
    fn registering_the_modules_keeps_what_is_on() {
        let mut app = App::new();
        register_server_modules(&mut app, &core_only());
        let registry = app.world().resource::<ServerModuleRegistry>();
        assert!(!registry.is_enabled("combat") && registry.is_enabled("bots"));
        assert!(app.world().contains_resource::<FeatureMessageRouter>());
    }
}
