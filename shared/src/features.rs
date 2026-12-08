//! What a world has on: its official modules and its packs (`ActiveFeatures`), chosen when it is
//! made from an experience (`ExperiencePreset`) and kept in its `world.ron` (`WorldManifest`).
//! The server sends them to each player as it joins (`AuthRegisterResponse::active_features`).
//!
//! A module off takes its moves away through the world rules (`apply_module_gates_to_rules`).

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

use crate::content::manifest::{resolve_pack_order, DiscoveredPack, PackCategory};
use crate::content::ExperiencePreset;
use crate::world::{CombatStyle, WorldRules};

/// The ids of the official modules of the base game, as `data/content/rustcraft/pack.ron`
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
    /// The Abyss, a pack (`data/content/abyss/`).
    pub const ABYSS: &str = "abyss";
}

/// Every official module, in the order of `rustcraft/pack.ron`.
pub const OFFICIAL_MODULES: [&str; 13] = [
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
];

/// The experience of everything on, the game as it was before the modules.
pub const FULL_EXPERIENCE: &str = "full";

/// The world rules each module holds the moves of: off, they are turned off.
const GATES: [(&str, &[&str]); 4] = [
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
        ],
    ),
    (
        ids::TRAVERSAL,
        &["grappling", "ziplining", "climbing", "rift_pearls"],
    ),
    (ids::MAGIC, &["blinking"]),
    (ids::SURVIVAL, &["hunger"]),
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
    /// Everything on: every official module and the Abyss, what a world made before the
    /// modules has.
    pub fn all_default() -> Self {
        Self {
            experience: FULL_EXPERIENCE.to_string(),
            enabled_modules: OFFICIAL_MODULES
                .into_iter()
                .chain([ids::ABYSS])
                .map(str::to_string)
                .collect(),
            enabled_packs: vec![ids::ABYSS.to_string()],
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
    /// without `TRAVERSAL`, the ether runes without `MAGIC`, hunger without `SURVIVAL`, and the
    /// classic blows without `COMBAT`. The rules of the modules on are left as they are.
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

/// Bevy run condition that returns `true` when feature/module `id` is enabled in `ActiveFeatures`
/// (or when no `ActiveFeatures` resource is present, preserving legacy all-on behaviour in tests).
pub fn feature_enabled(
    id: &'static str,
) -> impl Fn(Option<bevy_ecs::prelude::Res<ActiveFeatures>>) -> bool + Clone {
    move |features: Option<bevy_ecs::prelude::Res<ActiveFeatures>>| {
        features.is_none_or(|f| f.is_enabled(id))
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
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::content::manifest::discover_pack_manifests;
    use crate::content::{builtin_experiences, content};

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
    fn a_world_manifest_reads_back_as_written() {
        let mut rules = WorldRules::default();
        rules.set_by_name("hunger", "false").unwrap();
        rules.set_by_name("combat", "classic").unwrap();
        let mut features = ActiveFeatures::all_default();
        features
            .pack_versions
            .insert(ids::ABYSS.to_string(), "1.0.0".to_string());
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
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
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
        assert_eq!(features.enabled_packs, [ids::ABYSS]);
        assert_eq!(features.pack_versions[ids::ABYSS], "1.0.0");
        let classic = experiences.iter().find(|e| e.id == "classic").unwrap();
        let features = ActiveFeatures::from_experience(classic, &packs);
        assert!(features.enabled_packs.is_empty());
        assert!(!features.is_enabled(ids::ABYSS) && !features.is_enabled(ids::MAGIC));
        assert!(features.is_enabled(ids::SURVIVAL));
    }

    #[test]
    fn the_content_knows_the_module_or_the_pack_of_each_entry() {
        let content = content();
        let item = |name: &str| content.item_named(name).unwrap();
        // the spells and the runes are magic's
        let spells = crate::content::manifest::PackManifest::load(&crate::content::folder(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../data"),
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
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        let base = crate::content::folder(&data);
        let none: &[String] = &[];
        let without = crate::content::Content::load_packs_filtered(&base, Some(none)).unwrap();
        assert_eq!(without.module_content_counts(ids::ABYSS).blocks, 0);
        assert_eq!(without.pack_manifests().len(), 1);
        let abyss = vec![ids::ABYSS.to_string()];
        let with =
            crate::content::Content::load_packs_filtered(&base, Some(abyss.as_slice())).unwrap();
        assert!(with.module_content_counts(ids::ABYSS).blocks > 0);
        let all = crate::content::Content::load_packs_filtered(&base, None).unwrap();
        assert!(all.same_properties(&with));
    }
}
