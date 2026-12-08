//! What the menus of the packs list and change, apart from the UI: every official module of the
//! base game and every pack found on disk (`Catalog`), and the edits of a world's manifest
//! (`WorldManifest`) they make: turning one on or off, the issues of a choice, an experience
//! applied.

use std::collections::BTreeSet;
use std::path::Path;

use shared::content::experiences::experiences_folder;
use shared::content::{
    builtin_experiences, content, discover_pack_manifests, load_experiences, resolve_pack_order,
    DiscoveredPack, ExperiencePreset, LocalizedText, PackCategory, PackManifest,
};
use shared::features::{ids, PackEntry};
use shared::world::WorldRules;
use shared::{ActiveFeatures, WorldManifest};

use crate::i18n::language;

/// A row of the lists of the packs: an official module of the base game, or a pack.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: LocalizedText,
    pub summary: LocalizedText,
    pub version: String,
    /// `Core` for the core module, `FeatureModule` for the other official modules.
    pub category: PackCategory,
    /// Always on.
    pub locked: bool,
    /// Whether it is a pack, rather than a module of the base game.
    pub pack: bool,
    /// Whether its folder holds a built mod (`*.wasm`).
    pub wasm: bool,
    /// The ids it cannot go without.
    pub requires: Vec<String>,
    /// The ids it works with when they are on.
    pub optional: Vec<String>,
    /// The ids it cannot be on with.
    pub conflicts: Vec<String>,
    /// The keys it adds to the controls.
    pub keybinds: u32,
    /// The gauges it adds to the HUD.
    pub gauges: u32,
}

impl Entry {
    /// Its name in the language of the game.
    pub fn name(&self) -> &str {
        self.name.get(language().code())
    }

    /// Its summary in the language of the game.
    pub fn summary(&self) -> &str {
        self.summary.get(language().code())
    }
}

/// What keeps an entry that is on from working.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Issue {
    /// It requires this id, which is off or absent.
    Missing(String),
    /// It cannot be on with this id, which is.
    Conflict(String),
}

/// The official modules and the packs this game has, with the experiences it offers.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    /// The core module first, then the other official modules in the order of
    /// `rustcraft/pack.ron`, then the packs in the order of their folders.
    pub entries: Vec<Entry>,
    /// The packs found on disk, the base game's first, for `ActiveFeatures::from_experience`.
    pub discovered: Vec<DiscoveredPack>,
    /// The experiences a new world starts from, in their order.
    pub experiences: Vec<ExperiencePreset>,
}

impl Catalog {
    /// The catalog of the assets folder `assets`: its packs (`content/`), else those of the
    /// content loaded, and its experiences (`experiences/`), else the built-in ones.
    pub fn load(assets: &Path) -> Catalog {
        let discovered =
            discover_pack_manifests(&shared::content::folder(assets)).unwrap_or_else(|err| {
                bevy::log::warn!("Could not read the packs: {err}");
                content()
                    .pack_manifests()
                    .iter()
                    .map(|manifest| DiscoveredPack {
                        manifest: manifest.clone(),
                        path: Default::default(),
                        has_wasm: false,
                        synthesized: false,
                    })
                    .collect()
            });
        let experiences = load_experiences(&experiences_folder(assets)).unwrap_or_else(|err| {
            bevy::log::warn!("Could not read the experiences: {err}");
            builtin_experiences()
        });
        Catalog::new(discovered, experiences)
    }

    /// The catalog of these packs and experiences.
    pub fn new(discovered: Vec<DiscoveredPack>, experiences: Vec<ExperiencePreset>) -> Catalog {
        let mut entries = Vec::new();
        for pack in &discovered {
            if pack.manifest.category == PackCategory::Core {
                entries.extend(module_entries(&pack.manifest));
            } else {
                entries.push(pack_entry(pack));
            }
        }
        Catalog {
            entries,
            discovered,
            experiences,
        }
    }

    /// The entry `id`.
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// The experience `id`.
    pub fn experience(&self, id: &str) -> Option<&ExperiencePreset> {
        self.experiences
            .iter()
            .find(|experience| experience.id == id)
    }

    /// What keeps the entry `id` of `manifest` from working, when it is on.
    pub fn issues(&self, manifest: &WorldManifest, id: &str) -> Vec<Issue> {
        let Some(entry) = self.entry(id) else {
            return Vec::new();
        };
        if !is_on(manifest, id) {
            return Vec::new();
        }
        let missing = entry
            .requires
            .iter()
            .filter(|required| !is_on(manifest, required))
            .map(|required| Issue::Missing(required.clone()));
        let conflicts = entry
            .conflicts
            .iter()
            .filter(|other| is_on(manifest, other))
            .map(|other| Issue::Conflict(other.clone()));
        missing.chain(conflicts).collect()
    }

    /// Turns the entry `id` of `manifest` on or off. A locked entry stays on. The packs on stay
    /// in the order they load, and the rules of the moves of a module off are turned off.
    pub fn set_on(&self, manifest: &mut WorldManifest, id: &str, on: bool) {
        let Some(entry) = self.entry(id) else {
            return;
        };
        if entry.locked {
            return;
        }
        if entry.pack {
            match manifest.packs.iter_mut().find(|pack| pack.id == id) {
                Some(pack) => pack.enabled = on,
                None if on => manifest.packs.push(PackEntry {
                    id: id.to_string(),
                    version: entry.version.clone(),
                    enabled: true,
                }),
                None => {}
            }
            self.order_packs(manifest);
        } else {
            manifest.modules.insert(id.to_string(), on);
        }
        ActiveFeatures::from_manifest(manifest).apply_module_gates_to_rules(&mut manifest.rules);
    }

    /// Puts the packs of `manifest` in the order they load, when they can all be on together.
    fn order_packs(&self, manifest: &mut WorldManifest) {
        let manifests: Vec<PackManifest> = self
            .discovered
            .iter()
            .map(|pack| pack.manifest.clone())
            .collect();
        let enabled: BTreeSet<String> = manifest
            .packs
            .iter()
            .filter(|pack| pack.enabled)
            .map(|pack| pack.id.clone())
            .collect();
        if let Ok(order) = resolve_pack_order(&manifests, &enabled) {
            manifest.packs.sort_by_key(|pack| {
                order
                    .iter()
                    .position(|id| *id == pack.id)
                    .unwrap_or(usize::MAX)
            });
        }
    }

    /// The manifest of a world made from `experience`: its modules, the packs it names that are
    /// there, and its rules, those of the modules off turned off.
    pub fn manifest_of(&self, experience: &ExperiencePreset) -> WorldManifest {
        let features = ActiveFeatures::from_experience(experience, &self.discovered);
        let mut rules = WorldRules::default();
        if let Err(err) = experience.apply_rule_overrides(&mut rules) {
            bevy::log::warn!("{err}");
        }
        features.apply_module_gates_to_rules(&mut rules);
        features.to_manifest(rules)
    }

    /// The rules a world on these features starts with from its experience: the defaults, the
    /// experience's overrides when it is known, and the rules of the modules off turned off.
    pub fn preset_rules(&self, features: &ActiveFeatures) -> WorldRules {
        let mut rules = WorldRules::default();
        if let Some(experience) = self.experience(&features.experience) {
            if let Err(err) = experience.apply_rule_overrides(&mut rules) {
                bevy::log::warn!("{err}");
            }
        }
        features.apply_module_gates_to_rules(&mut rules);
        rules
    }

    /// What `manifest` brings: the official modules on, the rules they hold, the keys they add
    /// to the controls and the gauges they add to the HUD.
    pub fn footprint(&self, manifest: &WorldManifest) -> Footprint {
        let core = self
            .discovered
            .iter()
            .find(|pack| pack.manifest.category == PackCategory::Core);
        let mut footprint = Footprint::default();
        for entry in self
            .entries
            .iter()
            .filter(|entry| is_on(manifest, &entry.id))
        {
            footprint.keys += entry.keybinds;
            footprint.gauges += entry.gauges;
            if entry.pack {
                continue;
            }
            footprint.modules += 1;
            footprint.rules += core
                .and_then(|core| core.manifest.module(&entry.id))
                .map_or(0, |module| {
                    module.settings.iter().filter(|s| s.rule.is_some()).count()
                });
        }
        footprint
    }
}

/// What a choice of modules brings, for the summary of an experience.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Footprint {
    pub modules: usize,
    pub rules: usize,
    pub keys: u32,
    pub gauges: u32,
}

/// Whether the entry `id` is on in `manifest`. The core always is.
pub fn is_on(manifest: &WorldManifest, id: &str) -> bool {
    id == ids::CORE
        || manifest.modules.get(id).copied().unwrap_or(false)
        || manifest
            .packs
            .iter()
            .any(|pack| pack.id == id && pack.enabled)
}

/// The entries of the official modules of the base game's manifest.
fn module_entries(core: &PackManifest) -> impl Iterator<Item = Entry> + '_ {
    core.modules.iter().map(|module| Entry {
        id: module.id.clone(),
        name: module.name.clone(),
        summary: module.summary.clone(),
        version: core.version.clone(),
        category: if module.locked {
            PackCategory::Core
        } else {
            PackCategory::FeatureModule
        },
        locked: module.locked,
        pack: false,
        wasm: false,
        requires: module.requires.clone(),
        optional: Vec::new(),
        conflicts: Vec::new(),
        keybinds: module.extra_keybinds,
        gauges: module.extra_hud_gauges,
    })
}

/// The entry of a pack beside the base game.
fn pack_entry(pack: &DiscoveredPack) -> Entry {
    let manifest = &pack.manifest;
    // the base game is always there: only the other packs are asked for
    let ids_of = |deps: &[shared::content::PackDep]| {
        deps.iter()
            .map(|dep| dep.id.clone())
            .filter(|id| id != shared::content::manifest::CORE_PACK)
            .collect()
    };
    Entry {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        summary: manifest.summary.clone(),
        version: manifest.version.clone(),
        category: manifest.category,
        locked: false,
        pack: true,
        wasm: pack.has_wasm,
        requires: ids_of(&manifest.requires),
        optional: ids_of(&manifest.optional),
        conflicts: manifest.conflicts.clone(),
        keybinds: manifest
            .modules
            .iter()
            .map(|module| module.extra_keybinds)
            .sum(),
        gauges: manifest
            .modules
            .iter()
            .map(|module| module.extra_hud_gauges)
            .sum(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn catalog() -> Catalog {
        let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data");
        Catalog::load(&data)
    }

    #[test]
    fn the_catalog_lists_the_core_first_then_the_modules_then_the_packs() {
        let catalog = catalog();
        assert_eq!(catalog.entries[0].id, ids::CORE);
        assert!(catalog.entries[0].locked);
        assert!(catalog.entry(ids::MAGIC).is_some_and(|magic| !magic.pack));
        assert!(catalog.entry(ids::ABYSS).is_some_and(|abyss| abyss.pack));
        assert_eq!(catalog.experiences.len(), 6);
    }

    #[test]
    fn turning_a_module_off_turns_off_the_rules_of_its_moves() {
        let catalog = catalog();
        let mut manifest = WorldManifest::all_default();
        catalog.set_on(&mut manifest, ids::AIR_MOBILITY, false);
        assert!(!is_on(&manifest, ids::AIR_MOBILITY));
        assert!(!manifest.rules.gliding);
        catalog.set_on(&mut manifest, ids::CORE, false);
        assert!(is_on(&manifest, ids::CORE), "the core stays on");
    }

    #[test]
    fn a_pack_turned_on_is_listed_once_and_off_stays_listed_off() {
        let catalog = catalog();
        let classic = catalog.experience("classic").unwrap().clone();
        let mut manifest = catalog.manifest_of(&classic);
        assert!(!is_on(&manifest, ids::ABYSS));
        catalog.set_on(&mut manifest, ids::ABYSS, true);
        catalog.set_on(&mut manifest, ids::ABYSS, true);
        assert_eq!(
            manifest.packs.iter().filter(|p| p.id == ids::ABYSS).count(),
            1
        );
        catalog.set_on(&mut manifest, ids::ABYSS, false);
        assert!(!is_on(&manifest, ids::ABYSS));
    }

    #[test]
    fn everything_on_has_more_modules_and_rules_than_the_classic_game() {
        let catalog = catalog();
        let full = catalog.manifest_of(catalog.experience("full").unwrap());
        let classic = catalog.manifest_of(catalog.experience("classic").unwrap());
        let (full, classic) = (catalog.footprint(&full), catalog.footprint(&classic));
        assert_eq!(full.modules, 13);
        assert!(full.modules > classic.modules);
        assert!(full.rules > classic.rules);
        assert!(full.keys >= classic.keys);
    }
}
