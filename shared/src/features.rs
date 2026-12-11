//! What a world has on: its official modules and its packs (`ActiveFeatures`), chosen when it is
//! made from an experience (`ExperiencePreset`) and kept in its `world.ron` (`WorldManifest`).
//! The server sends them to each player as it joins (`AuthRegisterResponse::active_features`).
//!
//! A module off takes its moves away through the world rules (`apply_module_gates_to_rules`),
//! which shared movement code reads through one query surface (`MovementRules`).
//!
//! A feature sends its own messages in the envelope of the protocol (`FeatureMessage`), encoded
//! by `FeatureCodec`, rather than in new variants of the core message enums.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::Resource;
use bincode::Options;
use serde::{Deserialize, Serialize};

use crate::content::manifest::{resolve_pack_order, DiscoveredPack, PackCategory};
use crate::content::{builtin_experiences, ExperiencePreset};
use crate::messages::FeatureMessage;
use crate::world::{CombatStyle, WorldRules};

/// The ids of the official modules of the base game, as `assets/content/rustcraft/pack.toml`
/// declares them, and of the official packs.
pub mod ids {
    pub const CORE: &str = "rustcraft:core";
    pub const SURVIVAL: &str = "rustcraft:survival";
    pub const MAGIC: &str = "rustcraft:magic";
    pub const AIR_MOBILITY: &str = "rustcraft:air_mobility";
    pub const TRAVERSAL: &str = "rustcraft:traversal";
    pub const COMBAT: &str = "rustcraft:combat";
    pub const ENGINEERING: &str = "rustcraft:engineering";
    pub const ENCHANTING: &str = "rustcraft:enchanting";
    pub const VILLAGES: &str = "rustcraft:villages";
    pub const BOSSES: &str = "rustcraft:bosses";
    pub const PORTALS: &str = "rustcraft:portals";
    pub const GRAVITY: &str = "rustcraft:gravity";
    pub const MINIGAMES: &str = "rustcraft:minigames";
    pub const DISASTERS: &str = "rustcraft:disasters";
    pub const ELECTRICITY: &str = "rustcraft:electricity";
    /// Living in space: the air that thins up in the vault, the suit, the sealed rooms
    /// (`docs/rfcs/space-living.md`).
    pub const SPACE_LIVING: &str = "rustcraft:space_living";
    /// Spaceflight: the rockets and their parts (`docs/rfcs/space-living.md`, 5).
    pub const SPACE_SHIPS: &str = "rustcraft:space_ships";
    /// The Abyss, a pack (`assets/content/abyss/`).
    pub const ABYSS: &str = "abyss";
    /// Space, a pack (`assets/content/space/`).
    pub const SPACE: &str = "space";
}

/// Every official module, in the order of `rustcraft/pack.toml`.
pub const OFFICIAL_MODULES: [&str; 17] = [
    ids::CORE,
    ids::SURVIVAL,
    ids::MAGIC,
    ids::AIR_MOBILITY,
    ids::TRAVERSAL,
    ids::COMBAT,
    ids::ENGINEERING,
    ids::ENCHANTING,
    ids::VILLAGES,
    ids::BOSSES,
    ids::PORTALS,
    ids::GRAVITY,
    ids::MINIGAMES,
    ids::DISASTERS,
    ids::ELECTRICITY,
    ids::SPACE_LIVING,
    ids::SPACE_SHIPS,
];

/// The official modules added after worlds were saved without them, each with the module whose
/// worlds take it on: a manifest that does not list the first gets it on exactly when the second
/// is on (`WorldManifest::adopt_new_modules`). A module added without an entry here reaches new
/// worlds only, as the disasters did.
const ADOPTED_MODULES: [(&str, &str); 3] = [
    (ids::ELECTRICITY, ids::ENGINEERING),
    // the air only thins where a pack hangs a vault over the world (Space)
    (ids::SPACE_LIVING, ids::CORE),
    (ids::SPACE_SHIPS, ids::ENGINEERING),
];

/// The experience of everything on, the game as it was before the modules.
pub const FULL_EXPERIENCE: &str = "full";

/// The world rules each module holds the moves of: off, they are turned off.
const GATES: [(&str, &[&str]); 5] = [
    (
        ids::AIR_MOBILITY,
        &[
            "gliding",
            "flapping",
            "air_jumping",
            "rocketing",
            "slow_falling",
            "charged_jumping",
            "slamming",
            "gusting",
            "dashing",
            "jetpacking",
            "magnetising",
        ],
    ),
    (
        ids::TRAVERSAL,
        &["grappling", "ziplining", "climbing", "rift_pearls"],
    ),
    (ids::MAGIC, &["blinking"]),
    (ids::SURVIVAL, &["hunger"]),
    (ids::SPACE_LIVING, &["vacuum"]),
];

/// The modules and the packs a world has on.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ActiveFeatures {
    /// The experience the world was made from (`ExperiencePreset::id`).
    pub experience: String,
    /// The official modules on, and the packs on, by id.
    pub enabled_modules: BTreeSet<String>,
    /// The packs on beside the base game, by id, in the order they load.
    pub enabled_packs: Vec<String>,
    /// The version of each pack on.
    pub pack_versions: BTreeMap<String, String>,
}

impl Default for ActiveFeatures {
    fn default() -> Self {
        Self::all_default()
    }
}

impl ActiveFeatures {
    /// Everything on: every official module and the packs of the full experience (those whose
    /// manifest says `default_enabled`, which a test of the experiences holds), what a world
    /// made before the modules has.
    pub fn all_default() -> Self {
        let packs = full_experience_packs();
        Self {
            experience: FULL_EXPERIENCE.to_string(),
            enabled_modules: OFFICIAL_MODULES
                .into_iter()
                .map(str::to_string)
                .chain(packs.iter().cloned())
                .collect(),
            enabled_packs: packs.clone(),
            pack_versions: BTreeMap::new(),
        }
    }

    /// Whether the module or the pack `id` is on. The core always is.
    pub fn is_enabled(&self, id: &str) -> bool {
        id == ids::CORE || self.enabled_modules.contains(id)
    }

    /// What the manifest of a world has on.
    pub fn from_manifest(manifest: &WorldManifest) -> Self {
        let packs: Vec<&PackEntry> = manifest.packs.iter().filter(|pack| pack.enabled).collect();
        Self {
            experience: manifest.experience.clone(),
            enabled_modules: manifest
                .modules
                .iter()
                .filter(|(_, on)| **on)
                .map(|(id, _)| id.clone())
                .chain([ids::CORE.to_string()])
                .chain(packs.iter().map(|pack| pack.id.clone()))
                .collect(),
            enabled_packs: packs.iter().map(|pack| pack.id.clone()).collect(),
            pack_versions: packs
                .iter()
                .map(|pack| (pack.id.clone(), pack.version.clone()))
                .collect(),
        }
    }

    /// What a world made from `experience` has on, with the packs of `discovered`: the core
    /// and the modules it names, and the packs it names that are there, in the order they load
    /// (`resolve_pack_order`; in its order when they cannot all be on together).
    pub fn from_experience(experience: &ExperiencePreset, discovered: &[DiscoveredPack]) -> Self {
        let found = |id: &str| {
            discovered
                .iter()
                .find(|pack| pack.manifest.id == id && pack.manifest.category != PackCategory::Core)
        };
        let named: Vec<&DiscoveredPack> = experience
            .enabled_packs
            .iter()
            .filter_map(|id| found(id))
            .collect();
        let enabled: BTreeSet<String> = named.iter().map(|pack| pack.manifest.id.clone()).collect();
        let manifests: Vec<_> = discovered
            .iter()
            .map(|pack| pack.manifest.clone())
            .collect();
        let enabled_packs: Vec<String> = match resolve_pack_order(&manifests, &enabled) {
            Ok(order) => order
                .into_iter()
                .filter(|id| enabled.contains(id))
                .collect(),
            Err(_) => named.iter().map(|pack| pack.manifest.id.clone()).collect(),
        };
        Self {
            experience: experience.id.clone(),
            enabled_modules: experience
                .enabled_modules
                .iter()
                .cloned()
                .chain([ids::CORE.to_string()])
                .chain(enabled_packs.iter().cloned())
                .collect(),
            pack_versions: named
                .iter()
                .map(|pack| (pack.manifest.id.clone(), pack.manifest.version.clone()))
                .collect(),
            enabled_packs,
        }
    }

    /// Turns off the rules of the moves of the modules that are off: those of the wings and the
    /// air accessories without `AIR_MOBILITY`, the grapples, ziplines, ice axes and rift pearls
    /// without `TRAVERSAL`, the ether runes without `MAGIC`, hunger without `SURVIVAL`, the
    /// vacuum without `SPACE_LIVING`, and the classic blows without `COMBAT`. The rules of the modules on are left as they are.
    pub fn apply_module_gates_to_rules(&self, rules: &mut WorldRules) {
        for (module, gated) in GATES {
            if !self.is_enabled(module) {
                for rule in gated {
                    rules.set(rule, false);
                }
            }
        }
        if !self.is_enabled(ids::COMBAT) {
            rules.combat = CombatStyle::Classic;
        }
    }

    /// The manifest a world with these features and `rules` saves.
    pub fn to_manifest(&self, rules: WorldRules) -> WorldManifest {
        WorldManifest {
            experience: self.experience.clone(),
            packs: self
                .enabled_packs
                .iter()
                .map(|id| PackEntry {
                    id: id.clone(),
                    version: self.pack_versions.get(id).cloned().unwrap_or_default(),
                    enabled: true,
                })
                .collect(),
            modules: OFFICIAL_MODULES
                .into_iter()
                .map(|id| (id.to_string(), self.is_enabled(id)))
                .chain(
                    self.enabled_modules
                        .iter()
                        .filter(|id| id.contains(':') && !OFFICIAL_MODULES.contains(&id.as_str()))
                        .map(|id| (id.clone(), true)),
                )
                .collect(),
            rules,
            module_settings: BTreeMap::new(),
        }
    }
}

/// The packs of the built-in full experience, in its order: read once.
fn full_experience_packs() -> &'static Vec<String> {
    static PACKS: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
        builtin_experiences()
            .into_iter()
            .find(|experience| experience.id == FULL_EXPERIENCE)
            .map(|experience| experience.enabled_packs)
            .unwrap_or_default()
    });
    &PACKS
}

/// Bevy run condition that returns `true` when feature/module `id` is enabled in `ActiveFeatures`
/// (or when no `ActiveFeatures` resource is present, preserving legacy all-on behaviour in tests).
pub fn feature_enabled(
    id: &'static str,
) -> impl Fn(Option<bevy_ecs::prelude::Res<ActiveFeatures>>) -> bool + Clone {
    move |features: Option<bevy_ecs::prelude::Res<ActiveFeatures>>| {
        features.is_none_or(|f| f.is_enabled(id))
    }
}

/// A message of a feature, carried in the protocol's envelope (`FeatureMessage`): its type says
/// which feature it belongs to and the version of its encoding, which the receiver checks
/// before reading the payload.
pub trait FeatureCodec: Serialize + for<'de> Deserialize<'de> {
    /// The id of the feature, unique across the game and the packs: `rustcraft:magic/glyphs`.
    const FEATURE: &'static str;
    /// The version of the encoding: bumped with any change to the message's fields.
    const VERSION: u16 = 1;

    /// The envelope of this message, its payload in bincode as the game's messages are.
    fn encode(&self) -> Result<FeatureMessage, String> {
        let payload = bincode::options()
            .serialize(self)
            .map_err(|err| format!("could not encode a {} message: {err}", Self::FEATURE))?;
        Ok(FeatureMessage {
            feature: Self::FEATURE.to_string(),
            version: Self::VERSION,
            payload,
        })
    }

    /// The message `msg` carries, refused when it is of another feature or of another version
    /// of the encoding.
    fn decode(msg: &FeatureMessage) -> Result<Self, String> {
        if msg.feature != Self::FEATURE {
            return Err(format!(
                "a {} message is not a {} one",
                msg.feature,
                Self::FEATURE
            ));
        }
        if msg.version != Self::VERSION {
            return Err(format!(
                "a {} message of version {} is not of version {}",
                Self::FEATURE,
                msg.version,
                Self::VERSION
            ));
        }
        bincode::options()
            .deserialize(&msg.payload)
            .map_err(|err| format!("could not decode a {} message: {err}", Self::FEATURE))
    }
}

/// The moves a world lets its players do, from its rules and the modules it has on: the one
/// query surface of the shared movement and prediction code for the gated moves. A move is
/// allowed when its module is on and its rule is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementRules {
    rules: WorldRules,
    air_mobility: bool,
    traversal: bool,
    magic: bool,
}

impl MovementRules {
    pub fn from_world(rules: &WorldRules, features: &ActiveFeatures) -> Self {
        Self {
            rules: *rules,
            air_mobility: features.is_enabled(ids::AIR_MOBILITY),
            traversal: features.is_enabled(ids::TRAVERSAL),
            magic: features.is_enabled(ids::MAGIC),
        }
    }

    /// Gliding on wings.
    pub fn can_glide(&self) -> bool {
        self.air_mobility && self.rules.gliding
    }

    /// Throwing the hook of a grapple.
    pub fn can_grapple(&self) -> bool {
        self.traversal && self.rules.grappling
    }

    /// Hanging from the ziplines.
    pub fn can_zipline(&self) -> bool {
        self.traversal && self.rules.ziplining
    }

    /// Climbing walls with the ice axes.
    pub fn can_climb_ice_axes(&self) -> bool {
        self.traversal && self.rules.climbing
    }

    /// At least one of the moves of the air accessories: air jumps, rockets, slow falls,
    /// charged jumps, slams, gusts, dashes, the jetpack or the magnetic boots.
    pub fn can_air_moves(&self) -> bool {
        let rules = &self.rules;
        self.air_mobility
            && (rules.air_jumping
                || rules.rocketing
                || rules.slow_falling
                || rules.charged_jumping
                || rules.slamming
                || rules.gusting
                || rules.dashing
                || rules.jetpacking
                || rules.magnetising)
    }

    /// Casting the wizard spells, which no rule holds.
    pub fn can_cast_spells(&self) -> bool {
        self.magic
    }

    /// Casting the passage spells of the ether runes.
    pub fn can_cast_ether(&self) -> bool {
        self.magic && self.rules.blinking
    }
}

/// A pack a world's manifest lists.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PackEntry {
    pub id: String,
    pub version: String,
    pub enabled: bool,
}

/// What a world was made with, kept in its `world.ron` (`WorldMeta::manifest`): the experience,
/// the packs, which official modules are on, the rules, and the settings of the modules that
/// are no rule.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorldManifest {
    pub experience: String,
    #[serde(default)]
    pub packs: Vec<PackEntry>,
    /// Each official module by id, and whether it is on.
    #[serde(default)]
    pub modules: BTreeMap<String, bool>,
    #[serde(default)]
    pub rules: WorldRules,
    /// The settings of the modules and the packs that no world rule holds, by key, written as
    /// `WorldRules::set_by_name` reads a value.
    #[serde(default)]
    pub module_settings: BTreeMap<String, String>,
}

impl WorldManifest {
    /// The manifest of everything on with the default rules: what a world made before the
    /// manifests reads as.
    pub fn all_default() -> Self {
        ActiveFeatures::all_default().to_manifest(WorldRules::default())
    }

    /// Lists the modules of `ADOPTED_MODULES` a manifest saved before them does not list, each
    /// on exactly when the module it goes with is on. A module listed, on or off, is left as it
    /// is: a world that turned it off keeps it off.
    pub fn adopt_new_modules(&mut self) {
        for (new, with) in ADOPTED_MODULES {
            if !self.modules.contains_key(new) {
                let on = self.modules.get(with) == Some(&true);
                self.modules.insert(new.to_string(), on);
            }
        }
    }

    /// Turns on the packs that came after this world was made: those its experience, one of
    /// `experiences` and not the custom one, has on, that `installed` holds, and that the
    /// manifest does not list at all. A pack it lists is one the world has seen: on, or off
    /// because its player turned it off (`PackEntry::enabled`), and it stays so. A custom world
    /// keeps the packs its player picked. The packs on are put in the order they load. Returns
    /// the ids of those turned on.
    ///
    /// So a world of the full experience made before Space gets it, which changes nothing
    /// under the vault; the chunks it generated up there before stay as they were saved.
    pub fn adopt_new_packs(
        &mut self,
        experiences: &[ExperiencePreset],
        installed: &[DiscoveredPack],
    ) -> Vec<String> {
        let Some(experience) = experiences
            .iter()
            .find(|experience| experience.id == self.experience && !experience.custom)
        else {
            return Vec::new();
        };
        let mut adopted = Vec::new();
        for id in &experience.enabled_packs {
            if self.packs.iter().any(|pack| pack.id == *id) {
                continue;
            }
            let Some(pack) = installed.iter().find(|pack| {
                pack.manifest.id == *id && pack.manifest.category != PackCategory::Core
            }) else {
                continue;
            };
            self.packs.push(PackEntry {
                id: id.clone(),
                version: pack.manifest.version.clone(),
                enabled: true,
            });
            adopted.push(id.clone());
        }
        if !adopted.is_empty() {
            let manifests: Vec<_> = installed.iter().map(|pack| pack.manifest.clone()).collect();
            let enabled: BTreeSet<String> = self
                .packs
                .iter()
                .filter(|pack| pack.enabled)
                .map(|pack| pack.id.clone())
                .collect();
            if let Ok(order) = resolve_pack_order(&manifests, &enabled) {
                self.packs.sort_by_key(|pack| {
                    order
                        .iter()
                        .position(|id| *id == pack.id)
                        .unwrap_or(usize::MAX)
                });
            }
        }
        adopted
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::content::content;
    use crate::content::manifest::discover_pack_manifests;

    #[test]
    fn a_module_off_turns_off_the_rules_of_its_moves() {
        let mut rules = WorldRules::default();
        ActiveFeatures::all_default().apply_module_gates_to_rules(&mut rules);
        assert_eq!(
            rules,
            WorldRules::default(),
            "everything on changes nothing"
        );

        let core_only = ActiveFeatures {
            enabled_modules: [ids::CORE.to_string()].into(),
            enabled_packs: Vec::new(),
            ..ActiveFeatures::all_default()
        };
        let mut rules = WorldRules::default();
        core_only.apply_module_gates_to_rules(&mut rules);
        for (_, gated) in GATES {
            for rule in gated {
                assert_eq!(rules.get(rule), Some(false), "{rule}");
            }
        }
        assert_eq!(rules.combat, CombatStyle::Classic);
        // the rules of no module stay
        assert!(rules.pvp && rules.sliding && rules.bouncing && rules.blast_breaking);
        assert!(core_only.is_enabled(ids::CORE));
        assert!(!core_only.is_enabled(ids::MAGIC));
    }

    #[test]
    fn a_world_saved_before_electricity_gets_it_with_engineering() {
        let mut manifest = WorldManifest::all_default();
        manifest.modules.remove(ids::ELECTRICITY);
        manifest.adopt_new_modules();
        assert_eq!(manifest.modules.get(ids::ELECTRICITY), Some(&true));
        let mut without = WorldManifest::all_default();
        without.modules.remove(ids::ELECTRICITY);
        without.modules.insert(ids::ENGINEERING.into(), false);
        without.adopt_new_modules();
        assert_eq!(without.modules.get(ids::ELECTRICITY), Some(&false));
    }

    #[test]
    fn a_world_that_turned_electricity_off_keeps_it_off() {
        let mut manifest = WorldManifest::all_default();
        manifest.modules.insert(ids::ELECTRICITY.into(), false);
        assert_eq!(manifest.modules.get(ids::ENGINEERING), Some(&true));
        manifest.adopt_new_modules();
        assert_eq!(manifest.modules.get(ids::ELECTRICITY), Some(&false));
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Ping {
        at: [i32; 3],
        label: String,
    }

    impl FeatureCodec for Ping {
        const FEATURE: &'static str = "test:ping";
        const VERSION: u16 = 3;
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Pong(u8);

    impl FeatureCodec for Pong {
        const FEATURE: &'static str = "test:pong";
    }

    #[test]
    fn a_feature_message_reads_back_as_written() {
        let ping = Ping {
            at: [1, -2, 300],
            label: "hello".to_string(),
        };
        let msg = ping.encode().unwrap();
        assert_eq!(msg.feature, "test:ping");
        assert_eq!(msg.version, 3);
        assert_eq!(Ping::decode(&msg).unwrap(), ping);
        // through the envelope of the protocol too
        let wire = crate::game_message_to_payload(crate::messages::ClientToServerMessage::Feature(
            msg.clone(),
        ));
        let read: crate::messages::ClientToServerMessage =
            crate::payload_to_game_message(&wire).unwrap();
        assert_eq!(read, crate::messages::ClientToServerMessage::Feature(msg));
        assert_eq!(Pong::VERSION, 1, "the default version");
    }

    #[test]
    fn a_feature_message_of_another_version_is_refused() {
        let mut msg = Ping {
            at: [0; 3],
            label: String::new(),
        }
        .encode()
        .unwrap();
        msg.version = 2;
        let err = Ping::decode(&msg).unwrap_err();
        assert!(err.contains("version 2"), "{err}");
    }

    #[test]
    fn a_feature_message_of_another_feature_is_refused() {
        let msg = Pong(7).encode().unwrap();
        let err = Ping::decode(&msg).unwrap_err();
        assert!(err.contains("test:pong"), "{err}");
        assert_eq!(Pong::decode(&msg).unwrap(), Pong(7));
        // a payload that is not the message
        let mut broken = msg.clone();
        broken.payload = vec![];
        assert!(Pong::decode(&broken).is_err());
    }

    #[test]
    fn the_movement_rules_need_their_module_and_their_rule() {
        let all = MovementRules::from_world(&WorldRules::default(), &ActiveFeatures::all_default());
        assert!(all.can_glide() && all.can_grapple() && all.can_zipline());
        assert!(all.can_climb_ice_axes() && all.can_air_moves());
        assert!(all.can_cast_spells() && all.can_cast_ether());

        // a module off, its rules left on
        let mut features = ActiveFeatures::all_default();
        features.enabled_modules.remove(ids::TRAVERSAL);
        features.enabled_modules.remove(ids::MAGIC);
        let some = MovementRules::from_world(&WorldRules::default(), &features);
        assert!(!some.can_grapple() && !some.can_zipline() && !some.can_climb_ice_axes());
        assert!(!some.can_cast_spells() && !some.can_cast_ether());
        assert!(some.can_glide() && some.can_air_moves());

        // a rule off, its module on
        let mut rules = WorldRules {
            gliding: false,
            blinking: false,
            ..Default::default()
        };
        let some = MovementRules::from_world(&rules, &ActiveFeatures::all_default());
        assert!(!some.can_glide() && !some.can_cast_ether());
        assert!(some.can_cast_spells() && some.can_air_moves());
        // the air moves while any of them is on
        let air = GATES
            .iter()
            .find(|(module, _)| *module == ids::AIR_MOBILITY)
            .map(|(_, names)| {
                names
                    .iter()
                    .filter(|name| !["gliding", "flapping"].contains(name))
            })
            .unwrap();
        for rule in air {
            assert!(
                MovementRules::from_world(&rules, &ActiveFeatures::all_default()).can_air_moves(),
                "{rule}"
            );
            rules.set(rule, false);
        }
        assert!(!MovementRules::from_world(&rules, &ActiveFeatures::all_default()).can_air_moves());

        // the core alone, as the gates of the modules leave the rules
        let core_only = ActiveFeatures {
            enabled_modules: [ids::CORE.to_string()].into(),
            enabled_packs: Vec::new(),
            ..ActiveFeatures::all_default()
        };
        let mut rules = WorldRules::default();
        core_only.apply_module_gates_to_rules(&mut rules);
        let none = MovementRules::from_world(&rules, &core_only);
        assert!(!none.can_glide() && !none.can_grapple() && !none.can_zipline());
        assert!(!none.can_climb_ice_axes() && !none.can_air_moves());
        assert!(!none.can_cast_spells() && !none.can_cast_ether());
    }

    #[test]
    fn a_world_manifest_reads_back_as_written() {
        let mut rules = WorldRules::default();
        rules.set_by_name("hunger", "false").unwrap();
        rules.set_by_name("combat", "classic").unwrap();
        let mut features = ActiveFeatures::all_default();
        for pack in features.enabled_packs.clone() {
            features.pack_versions.insert(pack, "1.0.0".to_string());
        }
        features.enabled_modules.remove(ids::MAGIC);
        let mut manifest = features.to_manifest(rules);
        manifest
            .module_settings
            .insert("glow".to_string(), "9".to_string());
        let text = ron::ser::to_string_pretty(&manifest, ron::ser::PrettyConfig::new()).unwrap();
        let read: WorldManifest = ron::de::from_str(&text).unwrap();
        assert_eq!(read, manifest);
        assert!(!read.modules[ids::MAGIC]);
        assert_eq!(ActiveFeatures::from_manifest(&read), features);
        // a manifest written before a rule existed reads it as its default
        let old: WorldManifest =
            ron::de::from_str(r#"(experience: "full", rules: (pvp: false))"#).unwrap();
        assert!(!old.rules.pvp && old.rules.hunger);
        assert!(old.packs.is_empty());
    }

    #[test]
    fn the_features_of_an_experience_are_its_modules_and_its_packs() {
        let data = crate::paths::source_assets();
        let packs = discover_pack_manifests(&crate::content::folder(&data)).unwrap();
        let experiences = builtin_experiences();
        let full = experiences
            .iter()
            .find(|e| e.id == FULL_EXPERIENCE)
            .unwrap();
        let features = ActiveFeatures::from_experience(full, &packs);
        assert_eq!(
            features.enabled_modules,
            ActiveFeatures::all_default().enabled_modules
        );
        assert_eq!(features.enabled_packs, full.enabled_packs);
        assert!(features.is_enabled(ids::ABYSS) && features.is_enabled(ids::SPACE));
        assert_eq!(
            ActiveFeatures::all_default().enabled_packs,
            features.enabled_packs,
            "a world made before the manifests has the packs of a new one"
        );
        let classic = experiences.iter().find(|e| e.id == "classic").unwrap();
        let features = ActiveFeatures::from_experience(classic, &packs);
        assert!(features.enabled_packs.is_empty());
        assert!(!features.is_enabled(ids::ABYSS) && !features.is_enabled(ids::MAGIC));
        assert!(features.is_enabled(ids::SURVIVAL));
    }

    #[test]
    fn a_world_made_before_a_pack_of_its_experience_gets_it_and_a_pack_turned_off_stays_off() {
        let data = crate::paths::source_assets();
        let installed = discover_pack_manifests(&crate::content::folder(&data)).unwrap();
        let experiences = builtin_experiences();
        let full = experiences
            .iter()
            .find(|e| e.id == FULL_EXPERIENCE)
            .unwrap();
        let now = ActiveFeatures::from_experience(full, &installed).to_manifest(Default::default());
        let (first, later) = now
            .packs
            .split_first()
            .expect("the full experience has packs");
        assert!(
            !later.is_empty(),
            "the full experience has packs after its first"
        );
        // A world of the full experience made when only its first pack existed
        let mut old = now.clone();
        old.packs.truncate(1);
        let adopted = old.clone().adopt_new_packs(&experiences, &installed);
        assert_eq!(
            adopted,
            later.iter().map(|pack| pack.id.clone()).collect::<Vec<_>>()
        );
        let mut grown = old.clone();
        grown.adopt_new_packs(&experiences, &installed);
        assert_eq!(grown.packs, now.packs, "on, and in the order they load");
        assert_eq!(
            ActiveFeatures::from_manifest(&grown).enabled_packs,
            ActiveFeatures::from_manifest(&now).enabled_packs
        );
        // Seen once, it is listed: nothing more the next time
        assert!(grown.adopt_new_packs(&experiences, &installed).is_empty());

        // A pack its player turned off stays off
        let mut off = now.clone();
        off.packs[1].enabled = false;
        let before = off.clone();
        assert!(off.adopt_new_packs(&experiences, &installed).is_empty());
        assert_eq!(off, before);
        assert!(!ActiveFeatures::from_manifest(&off).is_enabled(&later[0].id));

        // A custom world keeps what its player picked, and another experience its own packs
        for experience in experiences.iter().filter(|e| e.id != FULL_EXPERIENCE) {
            let mut other = old.clone();
            other.experience = experience.id.clone();
            let adopted = other.adopt_new_packs(&experiences, &installed);
            if experience.custom {
                assert!(adopted.is_empty(), "{}", experience.id);
            }
            for id in &adopted {
                assert!(experience.enabled_packs.contains(id), "{}", experience.id);
            }
        }
        // A pack that is not installed is not turned on
        let mut bare = old.clone();
        let only_first: Vec<DiscoveredPack> = installed
            .iter()
            .filter(|pack| pack.manifest.id != later[0].id)
            .cloned()
            .collect();
        assert!(!bare
            .adopt_new_packs(&experiences, &only_first)
            .contains(&later[0].id));
        assert_eq!(bare.packs[0], *first);
    }

    #[test]
    fn the_content_knows_the_module_or_the_pack_of_each_entry() {
        let content = content();
        let item = |name: &str| content.item_named(name).unwrap();
        // the spells and the runes are magic's
        let spells = crate::content::manifest::PackManifest::load(&crate::content::folder(
            &crate::paths::source_assets(),
        ))
        .unwrap()
        .unwrap();
        assert_eq!(
            spells.origin_of_file("spells.ron"),
            ids::MAGIC,
            "spells.ron is magic's"
        );
        let magic = content.module_content_counts(ids::MAGIC);
        assert!(magic.items > 0, "{magic:?}");
        let magic_items: Vec<&str> = content
            .item_names
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                content.item_origin(crate::world::ItemId::from_index(*index as u16)) == ids::MAGIC
            })
            .map(|(_, name)| name.as_str())
            .collect();
        assert!(
            magic_items.iter().any(|name| name.contains("rune")),
            "{magic_items:?}"
        );
        assert!(
            magic_items.iter().any(|name| name.contains("staff")),
            "{magic_items:?}"
        );
        // the blocks of the Abyss are its own
        let abyss = content.module_content_counts(ids::ABYSS);
        assert!(abyss.blocks > 0, "{abyss:?}");
        let abyss_block = (0..content.blocks.len())
            .map(|index| crate::world::BlockId::from_index(index as u16))
            .find(|block| content.block_origin(*block) == ids::ABYSS)
            .unwrap();
        assert!(abyss_block.index() >= crate::world::BlockId::ENGINE.len());
        // the core's
        assert_eq!(
            content.block_origin(crate::world::BlockId::Stone),
            ids::CORE
        );
        assert_eq!(content.item_origin(item("stick")), ids::CORE);
        assert_eq!(content.mob_origin(crate::world::MobKind::ALL[0]), ids::CORE);
        let core = content.module_content_counts(ids::CORE);
        assert!(core.blocks > 0 && core.items > 0 && core.mobs > 0 && core.recipes > 0);
        // every entry has its origin
        assert_eq!(content.block_origins.len(), content.blocks.len());
        assert_eq!(content.item_origins.len(), content.items.len());
        assert_eq!(content.mob_origins.len(), content.mobs.len());
        assert_eq!(content.recipe_origins.len(), content.crafting.recipes.len());
        assert!(content
            .recipe_origins
            .iter()
            .all(|origin| !origin.is_empty()));
        assert!(content.mob_origins.iter().all(|origin| !origin.is_empty()));
        assert_eq!(content.pack_manifests()[0].id, "rustcraft");
    }

    #[test]
    fn the_packs_filtered_out_bring_nothing() {
        let data = crate::paths::source_assets();
        let base = crate::content::folder(&data);
        let none: &[String] = &[];
        let without = crate::content::Content::load_packs_filtered(&base, Some(none)).unwrap();
        assert_eq!(without.module_content_counts(ids::ABYSS).blocks, 0);
        assert_eq!(without.pack_manifests().len(), 1);
        let abyss = vec![ids::ABYSS.to_string()];
        let with =
            crate::content::Content::load_packs_filtered(&base, Some(abyss.as_slice())).unwrap();
        assert!(with.module_content_counts(ids::ABYSS).blocks > 0);
        assert_eq!(with.module_content_counts(ids::SPACE).blocks, 0);
        // every pack of the content is on by default: all of them on bring them all
        let defaults = ActiveFeatures::all_default().enabled_packs;
        let on = crate::content::Content::load_packs_filtered(&base, Some(&defaults)).unwrap();
        let all = crate::content::Content::load_packs_filtered(&base, None).unwrap();
        assert!(all.same_properties(&on));
    }
}
