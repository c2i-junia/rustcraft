//! The manifests of the packs: the `pack.toml` at the root of a pack's folder, which names the
//! pack, its version, what it needs and what it brings. The base game's own pack
//! (`assets/content/rustcraft/pack.toml`) also splits the game into its official modules
//! (`ModuleDef`): which content files each owns, and which world rules (`WorldRules`) it holds.
//! TOML, so that any tool (the hub, the wiki, a script) reads a pack without our code.
//!
//! A folder without a manifest is still a pack: a third-party pack made before the manifests
//! reads as one whose manifest is made up from its folder's name (`PackManifest::synthesized`).
//! A pack made before `pack.toml` has a `pack.ron` (`LEGACY_PACK_FILE`), read when there is no
//! `pack.toml`, with a warning.
//!
//! ```toml
//! schema = 1
//! id = "abyss"
//! version = "1.0.0"
//! name = { en = "The Abyss", fr = "L'Abysse" }
//! category = "ContentPack"
//! requires = [{ id = "rustcraft", version = ">=1.0" }]
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};

/// The name of a pack's manifest, at the root of its folder.
pub const PACK_FILE: &str = "pack.toml";

/// The name of the manifest of a pack made before `pack.toml`, in RON: read when the folder has
/// no `PACK_FILE`.
pub const LEGACY_PACK_FILE: &str = "pack.ron";

/// Whether the file named `name` is a pack's manifest, of today or of before (never content).
pub fn is_manifest_file(name: &std::ffi::OsStr) -> bool {
    name == PACK_FILE || name == LEGACY_PACK_FILE
}

/// The manifest of the pack in `pack_dir`: its `pack.toml`, else its `pack.ron` when it has one,
/// else where its `pack.toml` would be.
pub fn manifest_path(pack_dir: &Path) -> PathBuf {
    let path = pack_dir.join(PACK_FILE);
    let legacy = pack_dir.join(LEGACY_PACK_FILE);
    if !crate::web_files::is_file(&path) && crate::web_files::is_file(&legacy) {
        legacy
    } else {
        path
    }
}

/// The newest version of the manifest's layout this game reads.
pub const MANIFEST_SCHEMA: u32 = 1;

/// The id of the base game's pack, `assets/content/rustcraft/`.
pub const CORE_PACK: &str = "rustcraft";

/// What kind of pack it is, which the menus sort them by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PackCategory {
    /// The base game: always on.
    Core,
    /// A feature of the game shipped apart, which may be turned off.
    FeatureModule,
    /// Blocks, items, mobs, recipes, worldgen.
    #[default]
    ContentPack,
    /// Gameplay changes by code (`gameplay.wasm`).
    Mod,
    /// A game of the network (`games/*/`).
    Minigame,
    /// Textures, sounds and models only.
    ResourcePack,
}

/// A text in each language of the game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalizedText {
    pub en: String,
    /// The English text stands in when it is left out or empty.
    #[serde(default)]
    pub fr: String,
}

impl LocalizedText {
    /// The same text in every language.
    pub fn plain(text: &str) -> Self {
        Self {
            en: text.to_string(),
            fr: text.to_string(),
        }
    }

    /// The text in `lang` (`"en"`, `"fr"`), the English one for another language or an empty
    /// translation.
    pub fn get(&self, lang: &str) -> &str {
        match lang {
            "fr" if !self.fr.is_empty() => &self.fr,
            _ => &self.en,
        }
    }
}

/// A pack another one needs, or may use: its id and the versions that do
/// (`version_matches`). A `pack.toml` writes it `{ id = "rustcraft", version = ">=1.0" }`,
/// `["rustcraft", ">=1.0"]`, or `"rustcraft"` for any version (a `pack.ron` of before:
/// `(id: "rustcraft", version: ">=1.0")`, `("rustcraft", ">=1.0")` or `"rustcraft"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackDep {
    pub id: String,
    pub version: String,
}

impl PackDep {
    pub fn new(id: &str, version: &str) -> Self {
        Self {
            id: id.to_string(),
            version: version.to_string(),
        }
    }
}

impl<'de> Deserialize<'de> for PackDep {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct DepVisitor;

        impl<'de> Visitor<'de> for DepVisitor {
            type Value = PackDep;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a pack id, (id: \"…\", version: \"…\") or (\"…\", \"…\")")
            }

            fn visit_str<E: de::Error>(self, id: &str) -> Result<PackDep, E> {
                Ok(PackDep::new(id, "*"))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<PackDep, A::Error> {
                let id: String = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let version: Option<String> = seq.next_element()?;
                Ok(PackDep {
                    id,
                    version: version.unwrap_or_else(|| "*".to_string()),
                })
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<PackDep, A::Error> {
                #[derive(Deserialize)]
                #[serde(field_identifier, rename_all = "lowercase")]
                enum DepField {
                    Id,
                    Version,
                }
                let mut id = None;
                let mut version = None;
                while let Some(key) = map.next_key::<DepField>()? {
                    match key {
                        DepField::Id => id = Some(map.next_value::<String>()?),
                        DepField::Version => version = Some(map.next_value::<String>()?),
                    }
                }
                Ok(PackDep {
                    id: id.ok_or_else(|| de::Error::missing_field("id"))?,
                    version: version.unwrap_or_else(|| "*".to_string()),
                })
            }
        }

        // The binary encoding of the wire (`Content::pack_manifests`) cannot guess a shape:
        // there it is always the struct
        if deserializer.is_human_readable() {
            deserializer.deserialize_any(DepVisitor)
        } else {
            deserializer.deserialize_struct("PackDep", &["id", "version"], DepVisitor)
        }
    }
}

/// What a setting holds, with its default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingKind {
    /// On or off.
    Bool(bool),
    /// One of a few words.
    Enum {
        options: Vec<String>,
        default: String,
    },
    /// A whole number between `min` and `max`, by `step`.
    Range {
        min: i32,
        max: i32,
        step: i32,
        default: i32,
    },
}

impl SettingKind {
    /// The default as a world rule's value is written (`WorldRules::set_by_name`).
    pub fn default_value(&self) -> String {
        match self {
            Self::Bool(value) => value.to_string(),
            Self::Enum { default, .. } => default.clone(),
            Self::Range { default, .. } => default.to_string(),
        }
    }

    /// Whether `value` is one this setting may take.
    pub fn accepts(&self, value: &str) -> bool {
        match self {
            Self::Bool(_) => matches!(value, "true" | "false"),
            Self::Enum { options, .. } => options.iter().any(|option| option == value),
            Self::Range { min, max, .. } => value
                .parse::<i32>()
                .is_ok_and(|number| (*min..=*max).contains(&number)),
        }
    }

    fn flaw(&self) -> Option<String> {
        match self {
            Self::Bool(_) => None,
            Self::Enum { options, default } => (!options.contains(default))
                .then(|| format!("the default \"{default}\" is not one of its options")),
            Self::Range {
                min,
                max,
                step,
                default,
            } => {
                if *step <= 0 {
                    Some("a step of 1 at least".to_string())
                } else if min > max || !(*min..=*max).contains(default) {
                    Some(format!("the default {default} is not within {min}..={max}"))
                } else {
                    None
                }
            }
        }
    }
}

/// A setting of a pack or a module, shown in the menus of a new world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingDef {
    /// Unique within its pack.
    pub key: String,
    pub kind: SettingKind,
    /// The world rule it sets, by the name `/gamerule` gives it (`WorldRules::set_by_name`),
    /// when the engine holds it.
    #[serde(default)]
    pub rule: Option<String>,
    pub label: LocalizedText,
    #[serde(default)]
    pub help: Option<LocalizedText>,
}

/// An official module of the base game, as `rustcraft/pack.toml` declares it: a part of the game
/// that a world may go without.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleDef {
    /// `rustcraft:magic`.
    pub id: String,
    pub name: LocalizedText,
    #[serde(default)]
    pub summary: LocalizedText,
    /// The content files of the pack's folder it owns, by name (`spells.ron`): the blocks, items,
    /// mobs and recipes they define come from it (`Content::block_origin`). A file no module
    /// lists belongs to the core module.
    #[serde(default)]
    pub files: Vec<String>,
    /// The features of the engine it turns on, by name.
    #[serde(default)]
    pub features: Vec<String>,
    /// The modules it cannot go without, by id.
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub settings: Vec<SettingDef>,
    #[serde(default = "yes")]
    pub default_enabled: bool,
    /// Always on: the core.
    #[serde(default)]
    pub locked: bool,
    /// The keys it adds to the controls, for the menus' budget.
    #[serde(default)]
    pub extra_keybinds: u32,
    /// The gauges it adds to the HUD, for the menus' budget.
    #[serde(default)]
    pub extra_hud_gauges: u32,
}

/// Where a pack keeps its assets, relative to its folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackAssetsDef {
    #[serde(default)]
    pub textures: Option<String>,
    #[serde(default)]
    pub sounds: Option<String>,
    #[serde(default)]
    pub models: Option<String>,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub codex: Option<String>,
}

fn yes() -> bool {
    true
}

fn schema_one() -> u32 {
    1
}

/// The manifest of a pack, its `pack.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackManifest {
    /// The version of the layout of the file (`MANIFEST_SCHEMA`).
    #[serde(default = "schema_one")]
    pub schema: u32,
    /// The name of the pack's folder.
    pub id: String,
    /// `major.minor.patch`.
    pub version: String,
    pub name: LocalizedText,
    #[serde(default)]
    pub summary: LocalizedText,
    #[serde(default)]
    pub category: PackCategory,
    /// The icon, relative to the pack's folder.
    #[serde(default)]
    pub icon: Option<String>,
    /// The versions of the mod API its mods are built against.
    #[serde(default)]
    pub modapi: Option<String>,
    #[serde(default = "yes")]
    pub default_enabled: bool,
    #[serde(default)]
    pub requires: Vec<PackDep>,
    /// Packs ordered before it when they are on, which it does without.
    #[serde(default)]
    pub optional: Vec<PackDep>,
    /// Packs it cannot be on with, by id.
    #[serde(default)]
    pub conflicts: Vec<String>,
    /// What its mods may ask of the server.
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// The features of the engine it turns on, by name.
    #[serde(default)]
    pub features: Vec<String>,
    /// The official modules, for the base game's pack only.
    #[serde(default)]
    pub modules: Vec<ModuleDef>,
    #[serde(default)]
    pub assets: PackAssetsDef,
    #[serde(default)]
    pub settings: Vec<SettingDef>,
}

impl PackManifest {
    /// The manifest of a pack without a manifest, named after its folder `folder_name`.
    pub fn synthesized(folder_name: &str) -> Self {
        Self {
            schema: MANIFEST_SCHEMA,
            id: folder_name.to_string(),
            version: "0.0.0".to_string(),
            name: LocalizedText::plain(folder_name),
            summary: LocalizedText::default(),
            category: if folder_name == CORE_PACK {
                PackCategory::Core
            } else {
                PackCategory::ContentPack
            },
            icon: None,
            modapi: None,
            default_enabled: true,
            requires: Vec::new(),
            optional: Vec::new(),
            conflicts: Vec::new(),
            capabilities: Vec::new(),
            features: Vec::new(),
            modules: Vec::new(),
            assets: PackAssetsDef::default(),
            settings: Vec::new(),
        }
    }

    /// The manifest of the pack in `pack_dir` (`manifest_path`): its `pack.toml`, else its
    /// `pack.ron` of before, with a warning; `None` when the folder has neither. Fails with the
    /// file's path and the reason when it cannot be read or is not valid (`flaw`).
    pub fn load(pack_dir: &Path) -> Result<Option<PackManifest>, String> {
        let path = manifest_path(pack_dir);
        let text = match crate::web_files::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(format!("{}: {err}", path.display())),
        };
        let legacy = path
            .file_name()
            .is_some_and(|name| name == LEGACY_PACK_FILE);
        let manifest = if legacy {
            bevy_log::warn!(
                "{}: a pack.ron is still read, but pack.toml replaces it: write the pack's \
                 manifest in TOML (docs/reference/content-format.md)",
                path.display()
            );
            Self::parse_ron(&text)
        } else {
            Self::parse(&text)
        };
        Ok(Some(
            manifest.map_err(|err| format!("{}: {err}", path.display()))?,
        ))
    }

    /// The manifest of the pack in `pack_dir`, made up from its folder's name when it has none.
    pub fn load_or_synthesize(pack_dir: &Path) -> Result<PackManifest, String> {
        match Self::load(pack_dir)? {
            Some(manifest) => Ok(manifest),
            None => Ok(Self::synthesized(&folder_name(pack_dir))),
        }
    }

    /// The manifest the TOML `text` holds (a `pack.toml`), checked (`flaw`).
    pub fn parse(text: &str) -> Result<PackManifest, String> {
        let manifest: PackManifest = toml::from_str(text).map_err(|err| err.to_string())?;
        manifest.checked()
    }

    /// The manifest the RON `text` holds (a `pack.ron` of before `pack.toml`, read with
    /// `implicit_some`: `icon: "icon.png"`), checked (`flaw`).
    pub fn parse_ron(text: &str) -> Result<PackManifest, String> {
        let manifest: PackManifest =
            ron::de::from_str(&implicit_some(text)).map_err(|err| err.to_string())?;
        manifest.checked()
    }

    fn checked(self) -> Result<PackManifest, String> {
        match self.flaw() {
            Some(flaw) => Err(flaw),
            None => Ok(self),
        }
    }

    /// What makes this manifest unfit, `None` when it is sound: an empty id, a schema newer than
    /// this game reads, a version that is not numbers, two modules or two settings of the same
    /// id, a file two modules own, a setting whose default it cannot take.
    pub fn flaw(&self) -> Option<String> {
        if self.id.is_empty() {
            return Some("a pack has an id".to_string());
        }
        if self.schema > MANIFEST_SCHEMA {
            return Some(format!(
                "schema {} is newer than this game reads ({MANIFEST_SCHEMA})",
                self.schema
            ));
        }
        if parse_version(&self.version).is_none() {
            return Some(format!(
                "version \"{}\" is not numbers joined by dots",
                self.version
            ));
        }
        let mut modules = BTreeSet::new();
        let mut files = BTreeMap::new();
        for module in &self.modules {
            if !modules.insert(module.id.as_str()) {
                return Some(format!("module \"{}\" is declared twice", module.id));
            }
            for file in &module.files {
                if let Some(other) = files.insert(file.as_str(), module.id.as_str()) {
                    return Some(format!(
                        "file \"{file}\" is owned by both \"{other}\" and \"{}\"",
                        module.id
                    ));
                }
            }
        }
        for module in &self.modules {
            if let Some(missing) = module
                .requires
                .iter()
                .find(|required| !modules.contains(required.as_str()))
            {
                return Some(format!(
                    "module \"{}\" requires \"{missing}\", which the pack does not declare",
                    module.id
                ));
            }
        }
        let mut keys = BTreeSet::new();
        for setting in self.all_settings() {
            if !keys.insert(setting.key.as_str()) {
                return Some(format!("setting \"{}\" is declared twice", setting.key));
            }
            if let Some(flaw) = setting.kind.flaw() {
                return Some(format!("setting \"{}\": {flaw}", setting.key));
            }
        }
        None
    }

    /// The settings of the pack, then those of each of its modules.
    pub fn all_settings(&self) -> impl Iterator<Item = &SettingDef> {
        self.settings
            .iter()
            .chain(self.modules.iter().flat_map(|module| &module.settings))
    }

    /// The module declared as `id`.
    pub fn module(&self, id: &str) -> Option<&ModuleDef> {
        self.modules.iter().find(|module| module.id == id)
    }

    /// The id of the module a file left out of every module belongs to: `<pack id>:core`.
    pub fn core_module(&self) -> String {
        format!("{}:core", self.id)
    }

    /// Where the blocks, items, mobs and recipes of the content file `file_name` of this pack
    /// come from: the module that owns the file for a pack that declares modules (a file no
    /// module owns is the core module's), the pack itself otherwise.
    pub fn origin_of_file(&self, file_name: &str) -> String {
        if self.modules.is_empty() {
            return self.id.clone();
        }
        self.modules
            .iter()
            .find(|module| module.files.iter().any(|file| file == file_name))
            .map_or_else(|| self.core_module(), |module| module.id.clone())
    }

    /// What keeps the modules `enabled` from running together: a module on whose required
    /// module is off (`PackIssue::MissingDependency`, `version` `*`). The locked modules count
    /// as on.
    pub fn module_issues(&self, enabled: &BTreeSet<String>) -> Vec<PackIssue> {
        let on =
            |id: &str| enabled.contains(id) || self.module(id).is_some_and(|module| module.locked);
        let mut issues = Vec::new();
        for module in self.modules.iter().filter(|module| on(&module.id)) {
            for required in module.requires.iter().filter(|required| !on(required)) {
                issues.push(PackIssue::MissingDependency {
                    pack: module.id.clone(),
                    dependency: required.clone(),
                    required: "*".to_string(),
                    found: None,
                });
            }
        }
        issues
    }
}

/// `text` read with RON's `implicit_some`, so that an optional field is written plainly.
pub(crate) fn implicit_some(text: &str) -> String {
    format!("#![enable(implicit_some)] {text}")
}

/// The name of the folder `path`, as a pack's id.
fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A pack found on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct DiscoveredPack {
    pub manifest: PackManifest,
    pub path: PathBuf,
    /// Whether its folder holds a built mod (`*.wasm`).
    pub has_wasm: bool,
    /// Whether its manifest was made up, the folder having no manifest.
    pub synthesized: bool,
}

impl DiscoveredPack {
    /// The pack in `path`.
    pub fn read(path: &Path) -> Result<DiscoveredPack, String> {
        let loaded = PackManifest::load(path)?;
        let synthesized = loaded.is_none();
        let manifest = loaded.unwrap_or_else(|| PackManifest::synthesized(&folder_name(path)));
        let has_wasm = crate::web_files::read_dir(path).is_ok_and(|entries| {
            entries
                .into_iter()
                .any(|file| file.extension().is_some_and(|ext| ext == "wasm"))
        });
        Ok(DiscoveredPack {
            manifest,
            path: path.to_path_buf(),
            has_wasm,
            synthesized,
        })
    }
}

/// The base game's pack in `base` (`assets/content/rustcraft/`), then every pack beside it
/// (`pack_folders`), in the order of their folders' names.
pub fn discover_pack_manifests(base: &Path) -> Result<Vec<DiscoveredPack>, String> {
    let mut packs = vec![DiscoveredPack::read(base)?];
    for (_, folder) in super::pack_folders(base) {
        packs.push(DiscoveredPack::read(&folder)?);
    }
    Ok(packs)
}

/// Every pack of the folder `dir`, one per subfolder, in the order of their names: the network
/// packs of `games/`.
pub fn discover_packs_in(dir: &Path) -> Result<Vec<DiscoveredPack>, String> {
    let Ok(entries) = crate::web_files::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut folders: Vec<PathBuf> = entries
        .into_iter()
        .filter(|path| crate::web_files::is_dir(path))
        .collect();
    folders.sort();
    folders
        .iter()
        .map(|folder| DiscoveredPack::read(folder))
        .collect()
}

/// What keeps a set of packs (or of modules) from being on together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackIssue {
    /// `pack` requires `dependency` in a version `required`, which is off or absent
    /// (`found: None`) or in another version (`found`).
    MissingDependency {
        pack: String,
        dependency: String,
        required: String,
        found: Option<String>,
    },
    /// `pack` cannot be on with `other`, which is.
    Conflict { pack: String, other: String },
    /// These packs require each other in a loop, in the order of their ids.
    Cycle { packs: Vec<String> },
}

impl fmt::Display for PackIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingDependency {
                pack,
                dependency,
                required,
                found: None,
            } => write!(f, "{pack} requires {dependency} ({required}), which is off"),
            Self::MissingDependency {
                pack,
                dependency,
                required,
                found: Some(found),
            } => write!(
                f,
                "{pack} requires {dependency} {required}, but its version is {found}"
            ),
            Self::Conflict { pack, other } => write!(f, "{pack} cannot be on with {other}"),
            Self::Cycle { packs } => write!(f, "{} require each other", packs.join(", ")),
        }
    }
}

/// The ids of the packs of `packs` that are on, in the order they load: every pack after those
/// it requires, or uses (`optional`) when they are on, ties in the order of their ids. The
/// packs `enabled` names are on, and the core ones (`PackCategory::Core`) always. Fails with
/// every issue found: a required pack off, absent or in another version, a conflict between
/// two packs on, a loop of requirements.
pub fn resolve_pack_order(
    packs: &[PackManifest],
    enabled: &BTreeSet<String>,
) -> Result<Vec<String>, Vec<PackIssue>> {
    let on: BTreeMap<&str, &PackManifest> = packs
        .iter()
        .filter(|pack| pack.category == PackCategory::Core || enabled.contains(&pack.id))
        .map(|pack| (pack.id.as_str(), pack))
        .collect();
    let mut issues = Vec::new();
    for pack in on.values() {
        for dep in &pack.requires {
            match on.get(dep.id.as_str()) {
                None => issues.push(PackIssue::MissingDependency {
                    pack: pack.id.clone(),
                    dependency: dep.id.clone(),
                    required: dep.version.clone(),
                    found: None,
                }),
                Some(found) if !version_matches(&found.version, &dep.version) => {
                    issues.push(PackIssue::MissingDependency {
                        pack: pack.id.clone(),
                        dependency: dep.id.clone(),
                        required: dep.version.clone(),
                        found: Some(found.version.clone()),
                    })
                }
                Some(_) => {}
            }
        }
        for other in &pack.conflicts {
            // told once, by the first of the two
            let told = on
                .get(other.as_str())
                .is_some_and(|other| other.conflicts.contains(&pack.id) && other.id < pack.id);
            if on.contains_key(other.as_str()) && !told {
                issues.push(PackIssue::Conflict {
                    pack: pack.id.clone(),
                    other: other.clone(),
                });
            }
        }
    }

    // Kahn's sort over the packs on, the ready ones taken in the order of their ids
    let mut before: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (id, pack) in &on {
        let needs = pack
            .requires
            .iter()
            .chain(&pack.optional)
            .map(|dep| dep.id.as_str())
            .filter(|dep| on.contains_key(dep) && dep != id)
            .collect();
        before.insert(*id, needs);
    }
    let mut order: Vec<String> = Vec::with_capacity(on.len());
    let mut ready: BTreeSet<&str> = before
        .iter()
        .filter(|(_, needs)| needs.is_empty())
        .map(|(id, _)| *id)
        .collect();
    while let Some(id) = ready.pop_first() {
        order.push(id.to_string());
        before.remove(id);
        for (other, needs) in &mut before {
            if needs.remove(id) && needs.is_empty() {
                ready.insert(*other);
            }
        }
    }
    if !before.is_empty() {
        issues.push(PackIssue::Cycle {
            packs: before.keys().map(|id| id.to_string()).collect(),
        });
    }
    if issues.is_empty() {
        Ok(order)
    } else {
        Err(issues)
    }
}

/// The numbers of a version, `1.2.3`: `None` when it is not numbers joined by dots.
pub fn parse_version(version: &str) -> Option<Vec<u64>> {
    version
        .trim()
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect()
}

/// `a` against `b`, the missing numbers of the shorter taken as 0.
fn compare_versions(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    let length = a.len().max(b.len());
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    (0..length)
        .map(|i| at(a, i).cmp(&at(b, i)))
        .find(|order| order.is_ne())
        .unwrap_or(std::cmp::Ordering::Equal)
}

/// Whether `version` is one `requirement` takes: comparisons joined by commas, each `*`,
/// `>=1.0`, `>1.0`, `<=1.0`, `<1.0`, `=1.0`, or `^1.2` and a bare `1.2` (the same first number,
/// and at least this version). An unreadable version or requirement takes nothing.
pub fn version_matches(version: &str, requirement: &str) -> bool {
    let Some(version) = parse_version(version) else {
        return false;
    };
    requirement.split(',').all(|part| {
        let part = part.trim();
        if part.is_empty() || part == "*" {
            return true;
        }
        let (operator, number) = [">=", "<=", ">", "<", "=", "^"]
            .iter()
            .find_map(|operator| Some((*operator, part.strip_prefix(operator)?)))
            .unwrap_or(("^", part));
        let Some(wanted) = parse_version(number) else {
            return false;
        };
        let order = compare_versions(&version, &wanted);
        match operator {
            ">=" => order.is_ge(),
            "<=" => order.is_le(),
            ">" => order.is_gt(),
            "<" => order.is_lt(),
            "=" => order.is_eq(),
            _ => order.is_ge() && version.first() == wanted.first(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldRules;

    fn data() -> PathBuf {
        crate::paths::source_assets()
    }

    fn pack(id: &str, requires: &[&str]) -> PackManifest {
        PackManifest {
            requires: requires.iter().map(|dep| PackDep::new(dep, "*")).collect(),
            ..PackManifest::synthesized(id)
        }
    }

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn every_pack_of_the_game_has_a_manifest_that_resolves() {
        let content = discover_pack_manifests(&super::super::folder(&data())).unwrap();
        let network = discover_packs_in(&crate::paths::source_games()).unwrap();
        assert!(content.len() >= 2, "rustcraft and abyss");
        assert!(network.len() >= 10, "the games of the network");
        for pack in content.iter().chain(&network) {
            assert!(!pack.synthesized, "{} has no manifest", pack.path.display());
            assert!(
                pack.path.join(PACK_FILE).is_file(),
                "{} has no {PACK_FILE}",
                pack.path.display()
            );
            assert_eq!(
                pack.manifest.id,
                folder_name(&pack.path),
                "the id of a pack is its folder's name"
            );
        }
        assert_eq!(content[0].manifest.id, CORE_PACK);
        assert_eq!(content[0].manifest.category, PackCategory::Core);
        let manifests: Vec<PackManifest> = content
            .iter()
            .chain(&network)
            .map(|pack| pack.manifest.clone())
            .collect();
        let all: BTreeSet<String> = manifests.iter().map(|pack| pack.id.clone()).collect();
        let order = resolve_pack_order(&manifests, &all).unwrap();
        assert_eq!(order[0], CORE_PACK, "{order:?}");
        assert_eq!(order.len(), manifests.len());
    }

    #[test]
    fn the_modules_of_the_base_game_own_every_file_and_every_rule() {
        let base = super::super::folder(&data());
        let manifest = PackManifest::load(&base).unwrap().unwrap();
        // every module the features know is declared, and only those
        let declared: BTreeSet<&str> = manifest.modules.iter().map(|m| m.id.as_str()).collect();
        let known: BTreeSet<&str> = crate::features::OFFICIAL_MODULES.into_iter().collect();
        assert_eq!(declared, known);
        let core = manifest.module(crate::features::ids::CORE).unwrap();
        assert!(core.locked);
        assert_eq!(manifest.modules.iter().filter(|m| m.locked).count(), 1);
        // each file a module names exists, and each file is owned by one module at most
        for module in &manifest.modules {
            for file in &module.files {
                assert!(base.join(file).is_file(), "{}: no {file}", module.id);
            }
        }
        // every world rule is held by one setting, of the rule's kind and default
        let defaults = WorldRules::default();
        let mut rules: Vec<&str> = manifest
            .all_settings()
            .filter_map(|setting| setting.rule.as_deref())
            .collect();
        rules.sort();
        let mut names: Vec<&str> = WorldRules::NAMES
            .iter()
            .chain(&WorldRules::NUMBER_NAMES)
            .chain(&WorldRules::CHOICE_NAMES)
            .copied()
            .collect();
        names.sort();
        assert_eq!(rules, names);
        for setting in manifest.all_settings() {
            let rule = setting.rule.as_deref().unwrap();
            assert_eq!(
                defaults.get_by_name(rule),
                Some(setting.kind.default_value()),
                "{rule}"
            );
            let mut rules = WorldRules::default();
            rules
                .set_by_name(rule, &setting.kind.default_value())
                .unwrap();
        }
    }

    #[test]
    fn a_dependency_is_written_as_a_struct_a_tuple_or_an_id() {
        let deps: Vec<PackDep> = ron::de::from_str(
            r#"[(id: "rustcraft", version: ">=1.0"), ("abyss", "^1.2"), "lobby", (id: "x")]"#,
        )
        .unwrap();
        assert_eq!(
            deps,
            vec![
                PackDep::new("rustcraft", ">=1.0"),
                PackDep::new("abyss", "^1.2"),
                PackDep::new("lobby", "*"),
                PackDep::new("x", "*"),
            ]
        );
        // the same in a pack.toml
        #[derive(Deserialize)]
        struct Deps {
            deps: Vec<PackDep>,
        }
        let toml: Deps = toml::from_str(
            r#"deps = [{ id = "rustcraft", version = ">=1.0" }, ["abyss", "^1.2"], "lobby", { id = "x" }]"#,
        )
        .unwrap();
        assert_eq!(toml.deps, deps);
        // and over the wire, as a struct
        let bytes = bincode::serialize(&deps).unwrap();
        assert_eq!(bincode::deserialize::<Vec<PackDep>>(&bytes).unwrap(), deps);
    }

    #[test]
    fn a_manifest_reads_its_optional_fields_plainly_and_goes_over_the_wire() {
        let manifest = PackManifest::parse(
            r#"
                id = "amber"
                version = "1.2.0"
                name = { en = "Amber", fr = "Ambre" }
                icon = "icon.png"

                [[settings]]
                key = "glow"
                kind = { Range = { min = 0, max = 15, step = 1, default = 9 } }
                label = { en = "Glow" }
                help = { en = "How bright" }
            "#,
        )
        .unwrap();
        assert_eq!(manifest.icon.as_deref(), Some("icon.png"));
        assert_eq!(manifest.category, PackCategory::ContentPack);
        assert!(manifest.default_enabled);
        assert_eq!(manifest.settings[0].label.get("fr"), "Glow");
        let bytes = bincode::serialize(&manifest).unwrap();
        assert_eq!(
            bincode::deserialize::<PackManifest>(&bytes).unwrap(),
            manifest
        );
        // what is not sound is refused
        const NAMED: &str = r#"name = { en = "x" }"#;
        for (flawed, reason) in [
            (format!("id = \"\"\nversion = \"1.0\"\n{NAMED}"), "an id"),
            (format!("id = \"x\"\nversion = \"one\"\n{NAMED}"), "numbers"),
            (
                format!("schema = 9\nid = \"x\"\nversion = \"1\"\n{NAMED}"),
                "newer",
            ),
            (
                format!(
                    "id = \"x\"\nversion = \"1\"\n{NAMED}\n[[settings]]\nkey = \"k\"\n\
                     kind = {{ Enum = {{ options = [\"a\"], default = \"b\" }} }}\n\
                     label = {{ en = \"k\" }}"
                ),
                "not one of its options",
            ),
            (
                format!(
                    "id = \"x\"\nversion = \"1\"\n{NAMED}\n\
                     [[modules]]\nid = \"x:a\"\nname = {{ en = \"a\" }}\nfiles = [\"f.ron\"]\n\
                     [[modules]]\nid = \"x:b\"\nname = {{ en = \"b\" }}\nfiles = [\"f.ron\"]"
                ),
                "owned by both",
            ),
            (
                format!("id = \"x\"\nversion = \"1\"\n{NAMED}\ncolour = 3"),
                "colour",
            ),
        ] {
            let err = PackManifest::parse(&flawed).unwrap_err();
            assert!(err.contains(reason), "{err}");
        }
    }

    #[test]
    fn a_folder_without_a_manifest_is_a_pack_named_after_it() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("legacy");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(PackManifest::load(&folder), Ok(None));
        std::fs::write(folder.join("gameplay.wasm"), b"").unwrap();
        let pack = DiscoveredPack::read(&folder).unwrap();
        assert!(pack.synthesized && pack.has_wasm);
        assert_eq!(pack.manifest.id, "legacy");
        assert_eq!(pack.manifest.category, PackCategory::ContentPack);
        assert_eq!(pack.manifest.origin_of_file("any.ron"), "legacy");
    }

    /// A folder named `id` in a temporary folder, with these files.
    fn pack_folder(id: &str, files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(id);
        std::fs::create_dir(&folder).unwrap();
        for (name, text) in files {
            std::fs::write(folder.join(name), text).unwrap();
        }
        (dir, folder)
    }

    const AMBER_TOML: &str = r#"
        id = "amber"
        version = "2.0.0"
        name = { en = "Amber" }
        requires = [{ id = "rustcraft", version = ">=1.0" }]
    "#;
    const AMBER_RON: &str = r#"(
        id: "amber", version: "1.0.0", name: (en: "Amber"), icon: "icon.png",
        requires: [(id: "rustcraft", version: ">=1.0")],
    )"#;

    #[test]
    fn a_pack_toml_is_read() {
        let (_dir, folder) = pack_folder("amber", &[(PACK_FILE, AMBER_TOML)]);
        let pack = DiscoveredPack::read(&folder).unwrap();
        assert!(!pack.synthesized);
        assert_eq!(pack.manifest.id, "amber");
        assert_eq!(
            pack.manifest.requires,
            vec![PackDep::new("rustcraft", ">=1.0")]
        );
    }

    #[test]
    fn a_pack_made_before_pack_toml_is_still_read_from_its_pack_ron() {
        let (_dir, folder) = pack_folder("amber", &[(LEGACY_PACK_FILE, AMBER_RON)]);
        assert_eq!(manifest_path(&folder), folder.join(LEGACY_PACK_FILE));
        let pack = DiscoveredPack::read(&folder).unwrap();
        assert!(!pack.synthesized);
        assert_eq!(pack.manifest.icon.as_deref(), Some("icon.png"));
        assert_eq!(
            pack.manifest.requires,
            vec![PackDep::new("rustcraft", ">=1.0")]
        );
        // and its pack.ron is no content file
        assert!(is_manifest_file(std::ffi::OsStr::new(LEGACY_PACK_FILE)));
    }

    #[test]
    fn a_pack_toml_wins_over_a_pack_ron_beside_it() {
        let (_dir, folder) = pack_folder(
            "amber",
            &[(PACK_FILE, AMBER_TOML), (LEGACY_PACK_FILE, AMBER_RON)],
        );
        let from_toml = PackManifest::parse(AMBER_TOML).unwrap();
        assert_eq!(PackManifest::load(&folder), Ok(Some(from_toml)));
    }

    #[test]
    fn a_broken_pack_toml_names_its_file() {
        let (_dir, folder) = pack_folder("amber", &[(PACK_FILE, "id = ")]);
        let err = PackManifest::load(&folder).unwrap_err();
        assert!(err.contains(PACK_FILE), "{err}");
    }

    #[test]
    fn the_packs_load_after_those_they_require_ties_by_id() {
        let packs = [
            pack("rustcraft", &[]),
            pack("zeta", &["rustcraft"]),
            pack("alpha", &["zeta"]),
            pack("beta", &["rustcraft"]),
            pack("off", &[]),
        ];
        let order = resolve_pack_order(&packs, &set(&["zeta", "alpha", "beta"])).unwrap();
        assert_eq!(order, ["rustcraft", "beta", "zeta", "alpha"]);
    }

    #[test]
    fn a_required_pack_off_absent_or_too_old_is_missing() {
        let mut old = pack("abyss", &[]);
        old.version = "0.9.0".to_string();
        let mut needs_new = pack("deep", &[]);
        needs_new.requires = vec![PackDep::new("abyss", ">=1.0"), PackDep::new("gone", "*")];
        let issues = resolve_pack_order(
            &[old, needs_new, pack("rustcraft", &[])],
            &set(&["abyss", "deep"]),
        )
        .unwrap_err();
        assert_eq!(
            issues,
            vec![
                PackIssue::MissingDependency {
                    pack: "deep".into(),
                    dependency: "abyss".into(),
                    required: ">=1.0".into(),
                    found: Some("0.9.0".into()),
                },
                PackIssue::MissingDependency {
                    pack: "deep".into(),
                    dependency: "gone".into(),
                    required: "*".into(),
                    found: None,
                },
            ]
        );
        let issues =
            resolve_pack_order(&[pack("a", &["b"]), pack("b", &[])], &set(&["a"])).unwrap_err();
        assert!(matches!(
            &issues[..],
            [PackIssue::MissingDependency { found: None, .. }]
        ));
    }

    #[test]
    fn two_conflicting_packs_on_are_told_once() {
        let mut a = pack("a", &[]);
        a.conflicts = vec!["b".into()];
        let mut b = pack("b", &[]);
        b.conflicts = vec!["a".into()];
        let packs = [a, b];
        assert_eq!(
            resolve_pack_order(&packs, &set(&["a", "b"])).unwrap_err(),
            vec![PackIssue::Conflict {
                pack: "a".into(),
                other: "b".into()
            }]
        );
        assert_eq!(
            resolve_pack_order(&packs, &set(&["a"])),
            Ok(vec!["a".into()])
        );
    }

    #[test]
    fn a_loop_of_requirements_is_a_cycle() {
        let packs = [
            pack("a", &["b"]),
            pack("b", &["c"]),
            pack("c", &["a"]),
            pack("d", &[]),
        ];
        assert_eq!(
            resolve_pack_order(&packs, &set(&["a", "b", "c", "d"])).unwrap_err(),
            vec![PackIssue::Cycle {
                packs: vec!["a".into(), "b".into(), "c".into()]
            }]
        );
    }

    #[test]
    fn an_optional_pack_on_loads_first() {
        let mut a = pack("a", &[]);
        a.optional = vec![PackDep::new("b", "*")];
        let packs = [a, pack("b", &[])];
        assert_eq!(
            resolve_pack_order(&packs, &set(&["a", "b"])),
            Ok(vec!["b".into(), "a".into()])
        );
        assert_eq!(
            resolve_pack_order(&packs, &set(&["a"])),
            Ok(vec!["a".into()])
        );
    }

    #[test]
    fn versions_match_their_requirements() {
        for (version, requirement, matches) in [
            ("1.0.0", "*", true),
            ("1.0.0", ">=1.0", true),
            ("0.9", ">=1.0", false),
            ("1.2.3", "^1.2", true),
            ("2.0", "^1.2", false),
            ("1.2", "1.2", true),
            ("1.5", ">=1.0, <2", true),
            ("2.0", ">=1.0, <2", false),
            ("1.0", "=1.0.0", true),
            ("x", "*", false),
        ] {
            assert_eq!(
                version_matches(version, requirement),
                matches,
                "{version} {requirement}"
            );
        }
    }

    #[test]
    fn a_module_on_needs_the_modules_it_requires() {
        let manifest = PackManifest::load(&super::super::folder(&data()))
            .unwrap()
            .unwrap();
        let all: BTreeSet<String> = manifest.modules.iter().map(|m| m.id.clone()).collect();
        assert_eq!(manifest.module_issues(&all), vec![]);
        // the core is locked: on without being named
        assert_eq!(manifest.module_issues(&BTreeSet::new()), vec![]);
    }
}
