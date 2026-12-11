//! The experiences: ready-made choices of modules, packs and rules a new world starts from
//! (`assets/experiences/*.ron`), from the classic game to everything on. A world keeps what it
//! was made with in its manifest (`WorldManifest`), not the experience: editing one changes
//! only the worlds made after.
//!
//! ```ron
//! (
//!     id: "classic",
//!     name: (en: "Classic", fr: "Classique"),
//!     order: 0,
//!     enabled_modules: ["rustcraft:core", "rustcraft:survival"],
//!     rule_overrides: {"combat": "classic"},
//! )
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::manifest::{implicit_some, LocalizedText};
use crate::world::WorldRules;

/// A ready-made choice of modules, packs and rules for a new world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExperiencePreset {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default)]
    pub summary: LocalizedText,
    /// Where it is listed among the others, the lowest first.
    #[serde(default)]
    pub order: u32,
    /// The free choice: the player picks the modules and packs, from those listed here.
    #[serde(default)]
    pub custom: bool,
    /// The official modules on, by id (`features::ids`).
    #[serde(default)]
    pub enabled_modules: Vec<String>,
    /// The packs on beside the base game, by id.
    #[serde(default)]
    pub enabled_packs: Vec<String>,
    /// The world rules it changes, by the name `/gamerule` gives them, with their value as
    /// `WorldRules::set_by_name` reads it: `"false"`, `"classic"`, `"5"`.
    #[serde(default)]
    pub rule_overrides: BTreeMap<String, String>,
}

impl ExperiencePreset {
    /// The experience `text` holds.
    pub fn parse(text: &str) -> Result<ExperiencePreset, String> {
        ron::de::from_str(&implicit_some(text)).map_err(|err| err.to_string())
    }

    /// Sets the rules it overrides on `rules`. Fails on the first rule it names that is not one,
    /// or whose value the rule cannot take; the rules before are set.
    pub fn apply_rule_overrides(&self, rules: &mut WorldRules) -> Result<(), String> {
        for (name, value) in &self.rule_overrides {
            rules
                .set_by_name(name, value)
                .map_err(|err| format!("experience \"{}\": {err}", self.id))?;
        }
        Ok(())
    }
}

/// The experiences of the `*.ron` files of `dir`, in their order (`ExperiencePreset::order`,
/// then their ids). Fails with the file and the reason at the first that cannot be read, or
/// that has the id of another.
pub fn load_experiences(dir: &Path) -> Result<Vec<ExperiencePreset>, String> {
    let mut paths: Vec<PathBuf> = crate::web_files::read_dir(dir)
        .map_err(|err| format!("{}: {err}", dir.display()))?
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "ron"))
        .collect();
    paths.sort();
    let mut experiences: Vec<ExperiencePreset> = Vec::with_capacity(paths.len());
    for path in paths {
        let fail = |reason: String| format!("{}: {reason}", path.display());
        let text = crate::web_files::read_to_string(&path).map_err(|err| fail(err.to_string()))?;
        let experience = ExperiencePreset::parse(&text).map_err(fail)?;
        if experiences.iter().any(|known| known.id == experience.id) {
            return Err(fail(format!(
                "experience \"{}\" is defined twice",
                experience.id
            )));
        }
        experiences.push(experience);
    }
    sort(&mut experiences);
    Ok(experiences)
}

fn sort(experiences: &mut [ExperiencePreset]) {
    experiences.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
}

/// The experiences of the game's own files, built into it: what a game whose
/// `assets/experiences/` cannot be read lists.
///
/// # Panics
///
/// If one of the built-in files cannot be read, which the tests rule out.
pub fn builtin_experiences() -> Vec<ExperiencePreset> {
    let mut experiences: Vec<ExperiencePreset> = BUILTIN
        .iter()
        .map(|(name, text)| {
            ExperiencePreset::parse(text)
                .unwrap_or_else(|err| panic!("the built-in experience {name}: {err}"))
        })
        .collect();
    sort(&mut experiences);
    experiences
}

/// The files of `assets/experiences/`, by name.
const BUILTIN: [(&str, &str); 6] = [
    (
        "classic.ron",
        include_str!("../../../assets/experiences/classic.ron"),
    ),
    (
        "survival.ron",
        include_str!("../../../assets/experiences/survival.ron"),
    ),
    (
        "full.ron",
        include_str!("../../../assets/experiences/full.ron"),
    ),
    (
        "mobility.ron",
        include_str!("../../../assets/experiences/mobility.ron"),
    ),
    (
        "magic_abyss.ron",
        include_str!("../../../assets/experiences/magic_abyss.ron"),
    ),
    (
        "custom.ron",
        include_str!("../../../assets/experiences/custom.ron"),
    ),
];

/// The folder of the experiences in the assets folder `assets`.
pub fn experiences_folder(assets: &Path) -> PathBuf {
    assets.join("experiences")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::content::manifest::{discover_pack_manifests, resolve_pack_order, PackCategory};
    use crate::features::{ids, OFFICIAL_MODULES};

    fn data() -> PathBuf {
        crate::paths::source_assets()
    }

    #[test]
    fn the_experiences_of_the_game_are_sound() {
        let experiences = load_experiences(&experiences_folder(&data())).unwrap();
        assert_eq!(
            experiences,
            builtin_experiences(),
            "the built-in ones are the files"
        );
        let ids: Vec<&str> = experiences.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "classic",
                "survival",
                "full",
                "mobility",
                "magic_abyss",
                "custom"
            ]
        );
        let packs = discover_pack_manifests(&crate::content::folder(&data())).unwrap();
        let base = &packs[0].manifest;
        let pack_ids: BTreeSet<&str> = packs.iter().map(|p| p.manifest.id.as_str()).collect();
        for experience in &experiences {
            for module in &experience.enabled_modules {
                assert!(
                    OFFICIAL_MODULES.contains(&module.as_str()),
                    "{}: no module {module}",
                    experience.id
                );
            }
            assert!(
                experience.enabled_modules.iter().any(|m| m == ids::CORE),
                "{}: the core is on",
                experience.id
            );
            for pack in &experience.enabled_packs {
                assert!(
                    pack_ids.contains(pack.as_str()),
                    "{}: no pack {pack}",
                    experience.id
                );
            }
            let modules: BTreeSet<String> = experience.enabled_modules.iter().cloned().collect();
            assert_eq!(base.module_issues(&modules), vec![], "{}", experience.id);
            let enabled: BTreeSet<String> = experience.enabled_packs.iter().cloned().collect();
            let manifests: Vec<_> = packs.iter().map(|p| p.manifest.clone()).collect();
            resolve_pack_order(&manifests, &enabled)
                .unwrap_or_else(|issues| panic!("{}: {issues:?}", experience.id));
            let mut rules = WorldRules::default();
            experience.apply_rule_overrides(&mut rules).unwrap();
        }
        let custom: Vec<_> = experiences.iter().filter(|e| e.custom).collect();
        assert_eq!(custom.len(), 1);
        // everything on is the game as it was
        let full = experiences.iter().find(|e| e.id == "full").unwrap();
        let all: BTreeSet<&str> = full.enabled_modules.iter().map(String::as_str).collect();
        assert_eq!(all, OFFICIAL_MODULES.into_iter().collect::<BTreeSet<_>>());
        // and every pack of the content a new world has on
        let defaults: BTreeSet<&str> = packs
            .iter()
            .filter(|p| p.manifest.category != PackCategory::Core && p.manifest.default_enabled)
            .map(|p| p.manifest.id.as_str())
            .collect();
        let on: BTreeSet<&str> = full.enabled_packs.iter().map(String::as_str).collect();
        assert_eq!(on, defaults);
        assert!(full.rule_overrides.is_empty());
        let classic = experiences.iter().find(|e| e.id == "classic").unwrap();
        let mut rules = WorldRules::default();
        classic.apply_rule_overrides(&mut rules).unwrap();
        assert_eq!(rules.combat, crate::world::CombatStyle::Classic);
    }

    #[test]
    fn a_folder_with_two_experiences_of_one_id_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"(id: "same", name: (en: "Same"))"#;
        std::fs::write(dir.path().join("a.ron"), text).unwrap();
        std::fs::write(dir.path().join("b.ron"), text).unwrap();
        let err = load_experiences(dir.path()).unwrap_err();
        assert!(err.contains("b.ron") && err.contains("twice"), "{err}");
    }

    #[test]
    fn an_override_of_no_rule_is_refused() {
        let experience = ExperiencePreset::parse(
            r#"(id: "x", name: (en: "x"), rule_overrides: {"no_such_rule": "true"})"#,
        )
        .unwrap();
        let err = experience
            .apply_rule_overrides(&mut WorldRules::default())
            .unwrap_err();
        assert!(err.contains("no_such_rule"), "{err}");
    }
}
