//! The content files: each `*.ron` of a folder such as `assets/content/rustcraft/` defines some of
//! the blocks and items, named as the commands name them (`oak_log`), in the vocabulary of
//! `docs/rfcs/content-registry.md` (2.1-2.2). A file holds a map of blocks and a map of
//! items; every field of a definition may be left out, for its default:
//!
//! ```ron
//! (
//!     blocks: {
//!         "stone": (hardness: 1.5, tools: [Pickaxe], needs_tool: (kind: Pickaxe, level: 0),
//!                   drops: [(1, "cobblestone", 1)]),
//!         "torch": (look: Decoration, light: 14, hardness: 0.0, collision: None),
//!     },
//!     items: { "apple": (food_value: (4, 2.4), category: Nature) },
//! )
//! ```
//!
//! A block that leaves every field out is a solid whole block that cannot be broken, drops the
//! item of its name, if there is one, and shows the texture of its name (`OakLog` for
//! `oak_log`) on its six faces. An item that leaves every field out stacks by 64,
//! deals 1 point of damage, is filed under `Blocks`, and places the block of its name, if there
//! is one: such an item needs no entry at all. See the fields of `BlockDef` and `ItemDef`.
//!
//! Each block and each item is defined in one file only; the file names carry no meaning.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use bevy::math::bounding::Aabb3d;
use bevy::math::Vec3A;
use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde::Deserialize;

use super::biomes::BiomeFileDef;
use super::families::{FamilyDef, Replaced, Texts};
use super::manifest::{is_manifest_file, manifest_path, PackManifest};
use super::mobs::MobDef;
use super::recipes::{CraftingDefs, DistillingDef, FuelDef, RecipeDef, TagDef};
use super::trees::TreeFileDef;
use super::{
    tool_bit, Behaviour, BlockFlags, BlockProps, Content, Crafting, DisplayName, ItemProps, Look,
    Shape, Sway, Tint,
};
use crate::players::accessories::Accessory;
use crate::players::effects::EffectKind;
use crate::utils::{pascal_case, snake_case};
use crate::world::power::{specs::props_of, PowerDef};
use crate::world::{
    BlockHitbox, BlockId, BlockTransparency, Form, ItemCategory, ItemId, ItemType, MobKind,
    Palette, RequiredTool, Tool, ToolKind,
};

/// The highest level of light, which a block may give or take.
const MAX_LIGHT: u8 = 15;

/// The far corner of the cell, for a box: a fence or a wall is 1.5 high, as in Minecraft.
const BOX_TOP: Vec3A = Vec3A::new(1.0, 1.5, 1.0);

/// Why a set of content files cannot be installed: the file, then the block or item and what
/// is wrong with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentError {
    /// The file at fault, or the folder when no file is.
    pub file: PathBuf,
    /// What is wrong in it, which names the block or item when there is one.
    pub reason: String,
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.file.display(), self.reason)
    }
}

impl std::error::Error for ContentError {}

/// A block or an item that only the files define and that a load numbered anew: what to tell
/// whoever edits them, as a name mistyped defines a new block or item instead of changing the
/// one it meant. The item of a new block is not told apart from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewName {
    /// "block" or "item".
    pub kind: &'static str,
    pub name: String,
    /// The file that defines it.
    pub file: PathBuf,
    /// The name of another of its kind it is close to (`MAX_TYPO` edits or fewer), the one
    /// meant if it was mistyped.
    pub near: Option<String>,
}

/// Most edits that turn a new name into an existing one for `NewName::near`.
const MAX_TYPO: usize = 2;

impl fmt::Display for NewName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let file = self.file.file_name().unwrap_or(self.file.as_os_str());
        write!(
            f,
            "{} \"{}\" in {} is new",
            self.kind,
            self.name,
            file.to_string_lossy()
        )?;
        if let Some(near) = &self.near {
            write!(f, "; did you mean \"{near}\"?")?;
        }
        Ok(())
    }
}

/// The fewest insertions, removals and replacements of a character that turn `a` into `b`.
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let replaced = diagonal + usize::from(ca != *cb);
            diagonal = row[j + 1];
            row[j + 1] = replaced.min(row[j] + 1).min(diagonal + 1);
        }
    }
    row[b.len()]
}

impl Content {
    /// The content the files of `folder` define, read in the order of their names, the blocks
    /// and the items numbered as at the start of a process: those of the engine first
    /// (`BlockId::ENGINE`, `ItemId::ENGINE`), then the others in the order of their names, the
    /// item of each block only the files define among them. Every block of the engine must be
    /// defined, and every item of the engine that is not the item of a block. Nothing is
    /// installed: the caller decides.
    pub fn load(folder: &Path) -> Result<Content, ContentError> {
        Self::load_telling(folder, None).map(|(content, ..)| content)
    }

    /// The content the files of `folder` define, as `load` reads it, but numbered as `previous`
    /// is, the content it is to replace in a process: a block or an item keeps its number, a new
    /// one takes the next, and one `previous` has that the files no longer define keeps its
    /// number as a placeholder (`BlockProps::placeholder`, `ItemProps::PLACEHOLDER`).
    pub fn reload(folder: &Path, previous: &Content) -> Result<Content, ContentError> {
        Self::load_telling(folder, Some(previous)).map(|(content, ..)| content)
    }

    /// `reload` over `previous`, or `load` without, with the blocks and the items only the files
    /// define that it numbered anew, and the members of a family that a file writes out instead
    /// (`Replaced`), to be told to whoever edits the files.
    pub fn load_telling(
        folder: &Path,
        previous: Option<&Content>,
    ) -> Result<(Content, Vec<NewName>, Vec<Replaced>), ContentError> {
        let manifest = folder_manifest(folder)?;
        let paths = with_origins(ron_files(folder)?, &manifest);
        Self::load_files(folder, paths, vec![manifest], previous)
    }

    /// `load_telling` over the files of `base`, then over those of each pack beside it
    /// (`pack_folders`), in the order of their names: the content of the base game and of every
    /// pack of `content/`. Names are shared by all: a block or an item is defined in one file of
    /// one folder only. An error that no file is at fault for names `base`.
    pub fn load_packs(
        base: &Path,
        previous: Option<&Content>,
    ) -> Result<(Content, Vec<NewName>, Vec<Replaced>), ContentError> {
        Self::load_selected_packs(base, None, previous)
    }

    /// The content of the base game in `base` and of the packs beside it that `enabled_packs`
    /// names, by their ids or their folders' names, as `load_packs` reads it; every pack when
    /// `None`. The base game is always read.
    pub fn load_packs_filtered(
        base: &Path,
        enabled_packs: Option<&[String]>,
    ) -> Result<Content, String> {
        Self::load_selected_packs(base, enabled_packs, None)
            .map(|(content, ..)| content)
            .map_err(|err| err.to_string())
    }

    /// `load_packs` over the packs `enabled_packs` names, every pack when `None`.
    pub fn load_selected_packs(
        base: &Path,
        enabled_packs: Option<&[String]>,
        previous: Option<&Content>,
    ) -> Result<(Content, Vec<NewName>, Vec<Replaced>), ContentError> {
        let manifest = folder_manifest(base)?;
        let mut paths = with_origins(ron_files(base)?, &manifest);
        let mut manifests = vec![manifest];
        for (name, folder) in super::pack_folders(base) {
            let manifest = folder_manifest(&folder)?;
            let enabled = enabled_packs
                .is_none_or(|enabled| enabled.iter().any(|id| *id == name || *id == manifest.id));
            if enabled {
                paths.extend(with_origins(ron_files(&folder)?, &manifest));
                manifests.push(manifest);
            }
        }
        Self::load_files(base, paths, manifests, previous)
    }

    /// `load_telling` over the files `paths`, read in this order, each with the module or the
    /// pack it comes from, the errors that no file is at fault for named after `folder`.
    /// `manifests` are those of the packs read.
    fn load_files(
        folder: &Path,
        paths: Vec<(PathBuf, String)>,
        manifests: Vec<PackManifest>,
        previous: Option<&Content>,
    ) -> Result<(Content, Vec<NewName>, Vec<Replaced>), ContentError> {
        let in_folder = |reason: String| ContentError {
            file: folder.to_path_buf(),
            reason,
        };
        // the module or the pack each file's definitions come from
        let origins: HashMap<PathBuf, String> = paths.iter().cloned().collect();
        let origin_of = |path: &&Path| origins.get(*path).cloned().unwrap_or_default();
        let mut files = Vec::with_capacity(paths.len());
        for (path, _) in paths {
            let fail = |reason: String| ContentError {
                file: path.clone(),
                reason,
            };
            let text =
                crate::web_files::read_to_string(&path).map_err(|err| fail(err.to_string()))?;
            let defs: ContentFile =
                ron::de::from_str(&text).map_err(|err| fail(err.to_string()))?;
            files.push((path, defs));
        }
        // the families written out, then each definition `like` another completed from it
        let replaced = super::families::expand(&mut files)?;
        complete_likes(&mut files)?;

        // the numbers of the blocks and the items, before any definition refers to one
        let block_defs = || {
            files
                .iter()
                .flat_map(|(path, defs)| defs.blocks.0.iter().map(move |(name, _)| (name, path)))
        };
        let mut block_names: Vec<String> = match previous {
            Some(previous) => previous.block_names.clone(),
            None => BlockId::ENGINE.into_iter().map(engine_name).collect(),
        };
        let new_blocks = number_new("block", &mut block_names, block_defs())?;
        // the item of each block only the files define, but the states of one (the top of a door,
        // an open gate), which its item places, then the items only they define
        let mut item_names: Vec<String> = match previous {
            Some(previous) => previous.item_names.clone(),
            None => ItemId::ENGINE.into_iter().map(engine_item_name).collect(),
        };
        let engine_blocks = &block_names[..BlockId::ENGINE.len()];
        let states: HashSet<&String> = files
            .iter()
            .flat_map(|(_, defs)| &defs.blocks.0)
            .filter(|(name, def)| def.is_state_of_another(name))
            .map(|(name, _)| name)
            .collect();
        let block_items = block_defs()
            .filter(|(name, _)| !engine_blocks.contains(name) && !states.contains(name));
        let item_defs = files
            .iter()
            .flat_map(|(path, defs)| defs.items.0.iter().map(move |(name, _)| (name, path)));
        let new_items = number_new("item", &mut item_names, block_items.chain(item_defs))?;
        let new_names: Vec<NewName> = new_blocks
            .into_iter()
            .map(|(name, file)| NewName::near("block", name, file, &block_names))
            .chain(
                new_items
                    .into_iter()
                    .filter(|(name, _)| !block_names.contains(name))
                    .map(|(name, file)| NewName::near("item", name, file, &item_names)),
            )
            .collect();
        // the numbers of the kinds of mobs, which the spawn eggs name
        let kind_names = super::mobs::number_kinds(
            files.iter().flat_map(|(path, defs)| {
                defs.mobs
                    .0
                    .iter()
                    .map(move |(name, _)| (name, path.as_path()))
            }),
            folder,
            previous,
        )?;
        let mut names = Names::new(&block_names, &item_names).with_mobs(&kind_names);
        let (block_aliases, item_aliases) = names.add_aliases(&files)?;

        let (paths, files): (Vec<PathBuf>, Vec<ContentFile>) = files.into_iter().unzip();
        let mut crafting_defs = Vec::with_capacity(files.len());
        let mut mob_defs = Vec::with_capacity(files.len());
        let mut biome_defs = Vec::with_capacity(files.len());
        let mut tree_defs = Vec::with_capacity(files.len());
        let mut blocks: Vec<Option<(BlockProps, &Path)>> = vec![None; block_names.len()];
        let mut items: Vec<Option<(ItemProps, &Path)>> = vec![None; item_names.len()];
        // the names to show, by item; that of a block serves its item
        let mut block_display = HashMap::new();
        let mut item_display = std::collections::BTreeMap::new();
        for (file, defs) in paths.iter().zip(files) {
            let fail = |reason: String| ContentError {
                file: file.clone(),
                reason,
            };
            crafting_defs.push((
                file.as_path(),
                CraftingDefs {
                    tags: defs.tags,
                    recipes: defs.recipes,
                    smelting: defs.smelting,
                    fuel: defs.fuel,
                    distilling: defs.distilling,
                },
            ));
            mob_defs.push((file.as_path(), defs.mobs));
            biome_defs.push((file.as_path(), defs.biomes));
            tree_defs.push((file.as_path(), defs.trees));
            for (name, mut def) in defs.blocks.0 {
                let id = names.block("name", &name).map_err(&fail)?;
                if let Some(display) = def.name.take() {
                    block_display.insert(name.clone(), display.into());
                }
                let props = def
                    .build(&name, &names)
                    .and_then(|props| check_block(&props).map(|()| props))
                    .map_err(|reason| fail(format!("block \"{name}\": {reason}")))?;
                if let Some((_, other)) = blocks[id.index()].replace((props, file.as_path())) {
                    return Err(fail(format!(
                        "block \"{name}\" is also defined in {}",
                        other.display()
                    )));
                }
            }
            for (name, mut def) in defs.items.0 {
                let id = names.item("name", &name).map_err(&fail)?;
                if let Some(display) = def.name.take() {
                    item_display.insert(id.index() as u16, display.into());
                }
                let props = def
                    .build(&name, &names)
                    .and_then(|props| check_item(&props).map(|()| props))
                    .map_err(|reason| fail(format!("item \"{name}\": {reason}")))?;
                if let Some((_, other)) = items[id.index()].replace((props, file.as_path())) {
                    return Err(fail(format!(
                        "item \"{name}\" is also defined in {}",
                        other.display()
                    )));
                }
            }
        }

        for (name, block) in block_names.iter().zip(&blocks).take(BlockId::ENGINE.len()) {
            if block.is_none() {
                return Err(in_folder(format!("block \"{name}\" is defined in no file")));
            }
        }
        let mut item_props = Vec::with_capacity(item_names.len());
        let mut item_origins = Vec::with_capacity(item_names.len());
        for (index, (name, item)) in item_names.iter().zip(items).enumerate() {
            let block_file = names
                .blocks
                .get(name)
                .and_then(|block| blocks[block.index()].as_ref())
                .map(|(_, file)| *file);
            let item_file = item.as_ref().map(|(_, file)| *file).or(block_file);
            item_origins.push(match item_file {
                Some(file) => origin_of(&file),
                None => previous_origin(previous.map(|p| &p.item_origins), index),
            });
            let defined_block = block_file.is_some();
            let props = match item {
                Some((props, _)) => props,
                // the item of a block needs no entry
                None if defined_block => ItemDef::default()
                    .build(name, &names)
                    .map_err(|reason| in_folder(format!("item \"{name}\": {reason}")))?,
                // one the files defined before, kept in its place
                None if index >= ItemId::ENGINE.len() => ItemProps::PLACEHOLDER,
                None => return Err(in_folder(format!("item \"{name}\" is defined in no file"))),
            };
            item_props.push(props);
            if let Some(display) = block_display.remove(name) {
                item_display.entry(index as u16).or_insert(display);
            }
        }
        // where each recipe comes from: each definition of a file makes one, in their order
        let recipe_origins: Vec<String> = crafting_defs
            .iter()
            .flat_map(|(file, defs)| std::iter::repeat_n(origin_of(file), defs.recipes.len()))
            .collect();
        // where each kind of mob comes from: its file, or the previous content for a kind
        // of a pack the files no longer define
        let mut mob_origins: Vec<String> = (0..kind_names.len())
            .map(|index| previous_origin(previous.map(|p| &p.mob_origins), index))
            .collect();
        for (file, defs) in &mob_defs {
            for (name, _) in &defs.0 {
                if let Some(index) = kind_names.iter().position(|known| known == name) {
                    mob_origins[index] = origin_of(file);
                }
            }
        }
        let crafting = Crafting::build(crafting_defs, folder, &names, &item_props)?;
        let (mob_names, mobs) =
            super::mobs::build(mob_defs, kind_names, folder, &names, &item_props, previous)?;
        let trees = super::trees::build(tree_defs, folder, &names)?;
        let biomes = super::biomes::build(biome_defs, folder, &names, &trees)?;
        let debug = blocks[BlockId::Debug.index()]
            .as_ref()
            .map(|(props, _)| BlockProps::placeholder(props))
            .expect("an engine block");
        let block_origins = blocks
            .iter()
            .enumerate()
            .map(|(index, block)| match block {
                Some((_, file)) => origin_of(file),
                None => previous_origin(previous.map(|p| &p.block_origins), index),
            })
            .collect();
        let content = Content {
            generation: 0,
            block_idents: block_names.iter().map(|name| pascal_case(name)).collect(),
            block_names,
            blocks: blocks
                .into_iter()
                .map(|block| block.map_or_else(|| debug.clone(), |(props, _)| props))
                .collect(),
            item_idents: item_names.iter().map(|name| pascal_case(name)).collect(),
            item_names,
            items: item_props,
            item_display,
            block_aliases,
            item_aliases,
            crafting,
            mob_names,
            mobs,
            block_origins,
            item_origins,
            mob_origins,
            recipe_origins,
            pack_manifests: manifests,
            biomes,
            trees,
        };
        Ok((content, new_names, replaced))
    }

    /// Whether `other` holds the same properties, whatever their generations.
    pub fn same_properties(&self, other: &Content) -> bool {
        self.block_names == other.block_names
            && self.blocks == other.blocks
            && self.item_names == other.item_names
            && self.items == other.items
            && self.item_display == other.item_display
            && self.block_aliases == other.block_aliases
            && self.item_aliases == other.item_aliases
            && self.crafting == other.crafting
            && self.mob_names == other.mob_names
            && self.mobs == other.mobs
            && self.block_origins == other.block_origins
            && self.item_origins == other.item_origins
            && self.mob_origins == other.mob_origins
            && self.recipe_origins == other.recipe_origins
            && self.pack_manifests == other.pack_manifests
            && self.biomes == other.biomes
            && self.trees == other.trees
    }

    /// Whether the chunks are drawn alike with `other`: no block changes the properties the
    /// meshes are made from (`palette`, `visibility`, `light_opacity`, `light_emission`,
    /// `flags`, `look`, `hitbox` and `ray_hitbox`, which a `Shape::Box` is drawn from, and
    /// `ambience`, whose blocks the meshing counts).
    pub fn draws_like(&self, other: &Content) -> bool {
        if self.block_names != other.block_names {
            return false;
        }
        self.blocks.iter().zip(&other.blocks).all(|(a, b)| {
            a.palette == b.palette
                && a.visibility == b.visibility
                && a.light_opacity == b.light_opacity
                && a.light_emission == b.light_emission
                && a.flags == b.flags
                && a.look == b.look
                && a.hitbox == b.hitbox
                && a.ray_hitbox == b.ray_hitbox
                && a.ambience == b.ambience
        })
    }
}

/// The content files of `folder`: its `*.ron` but a manifest of before (`pack.ron`), in the
/// order of their names.
fn ron_files(folder: &Path) -> Result<Vec<PathBuf>, ContentError> {
    let mut paths = crate::web_files::read_dir(folder)
        .map_err(|err| ContentError {
            file: folder.to_path_buf(),
            reason: err.to_string(),
        })?
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "ron"))
        .filter(|path| path.file_name().is_none_or(|name| !is_manifest_file(name)))
        .collect::<Vec<_>>();
    paths.sort();
    Ok(paths)
}

/// The manifest of the pack in `folder` (`PackManifest::load`), made up from its name when it
/// has none: a folder of content files without one, as the tests make, is the base game's.
fn folder_manifest(folder: &Path) -> Result<PackManifest, ContentError> {
    let loaded = PackManifest::load(folder).map_err(|reason| ContentError {
        file: manifest_path(folder),
        reason,
    })?;
    Ok(loaded.unwrap_or_else(|| {
        let name = folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        PackManifest::synthesized(&name)
    }))
}

/// Each of `paths`, the files of the pack of `manifest`, with where its definitions come from
/// (`PackManifest::origin_of_file`).
fn with_origins(paths: Vec<PathBuf>, manifest: &PackManifest) -> Vec<(PathBuf, String)> {
    paths
        .into_iter()
        .map(|path| {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let origin = manifest.origin_of_file(&name);
            (path, origin)
        })
        .collect()
}

/// The origin `previous` gives the entry `index`, empty when it has none: one the files no
/// longer define, kept in its place.
fn previous_origin(previous: Option<&Vec<String>>, index: usize) -> String {
    previous
        .and_then(|origins| origins.get(index))
        .cloned()
        .unwrap_or_default()
}

/// The name of a block of the engine in the files: `oak_log` for `BlockId::OakLog`.
pub(super) fn engine_name(id: BlockId) -> String {
    snake_case(&format!("{id:?}"))
}

/// The name of an item of the engine in the files: `oak_log` for `ItemId::OakLog`.
pub(super) fn engine_item_name(id: ItemId) -> String {
    snake_case(&format!("{id:?}"))
}

/// Numbers after `known` each name of `defined`, with the file that defines it, that `known`
/// lacks, in the order of the names. Returns those, which must be names a block or an item may
/// have (`content_name_flaw`).
fn number_new<'a>(
    kind: &str,
    known: &mut Vec<String>,
    defined: impl Iterator<Item = (&'a String, &'a PathBuf)>,
) -> Result<Vec<(String, PathBuf)>, ContentError> {
    let mut new: Vec<(String, PathBuf)> = Vec::new();
    for (name, path) in defined {
        if known.contains(name) || new.iter().any(|(other, _)| other == name) {
            continue;
        }
        if let Some(reason) = content_name_flaw(kind, name) {
            return Err(ContentError {
                file: path.clone(),
                reason,
            });
        }
        new.push((name.clone(), path.clone()));
    }
    new.sort();
    known.extend(new.iter().map(|(name, _)| name.clone()));
    Ok(new)
}

impl NewName {
    /// The new `kind` named `name` in `file`, and the name of `known` it is nearest to, if any
    /// is `MAX_TYPO` edits or fewer away.
    fn near(kind: &'static str, name: String, file: PathBuf, known: &[String]) -> Self {
        let near = known
            .iter()
            .filter(|other| **other != name)
            .map(|other| (edit_distance(&name, other), other))
            .filter(|(distance, _)| *distance <= MAX_TYPO)
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, other)| other.clone());
        Self {
            kind,
            name,
            file,
            near,
        }
    }
}

/// The namespace of the names written bare: those of the base game.
pub const BASE_NAMESPACE: &str = "rustcraft";

/// The namespace and the local part of the content name `name`: `("abyss", "glowcap")` for
/// `abyss:glowcap`, and `(BASE_NAMESPACE, name)` for a bare name such as `dirt`. Splits at the
/// first `:` only; whether the name is well formed is `is_content_name`'s.
pub fn split_namespace(name: &str) -> (&str, &str) {
    name.split_once(':').unwrap_or((BASE_NAMESPACE, name))
}

/// `name` as the content stores it: without its `rustcraft:` prefix, so that `rustcraft:dirt`
/// names what `dirt` names. Other names are returned as they are.
pub fn canonical_name(name: &str) -> &str {
    match split_namespace(name) {
        (BASE_NAMESPACE, local) => local,
        _ => name,
    }
}

/// Whether `word` is one part of a content name: words in lowercase and digits joined by `_`,
/// which reads back from its Rust name (`pascal_case`), as `oak_log` from `OakLog`.
fn is_content_word(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_lowercase())
        && word
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && snake_case(&pascal_case(word)) == word
}

/// Whether `name` may name a block, an item, a kind of mob or a tag: a bare name (`oak_log`,
/// of the base game), or a namespace and a name joined by one `:` (`abyss:glowcap`), each words
/// in lowercase and digits joined by `_`.
pub(super) fn is_content_name(name: &str) -> bool {
    match name.split_once(':') {
        None => is_content_word(name),
        Some((namespace, local)) => is_content_word(namespace) && is_content_word(local),
    }
}

/// What is wrong with `name` as the name of a new `kind`, `None` when it may be one: written
/// as `is_content_name` says, and bare rather than in the base game's namespace.
pub(super) fn content_name_flaw(kind: &str, name: &str) -> Option<String> {
    if !is_content_name(name) {
        return Some(format!(
            "{kind} \"{name}\": a name is words in lowercase joined by _, as oak_log, \
             optionally after a namespace and one :, as abyss:glowcap"
        ));
    }
    if canonical_name(name) != name {
        return Some(format!(
            "{kind} \"{name}\": a name of the base game is written bare, as {}",
            canonical_name(name)
        ));
    }
    None
}

/// The blocks, items and kinds of mobs by their names in the files.
pub(super) struct Names {
    pub blocks: HashMap<String, BlockId>,
    pub items: HashMap<String, ItemId>,
    /// Each kind by its name (`gust_owl`, `abyss_wyvern`), and each kind of the engine by the
    /// name of its variant too (`GustOwl`); none before `with_mobs`.
    pub mobs: HashMap<String, MobKind>,
}

impl Names {
    /// The blocks of `block_names` and the items of `item_names`, numbered by their places.
    pub fn new(block_names: &[String], item_names: &[String]) -> Self {
        Self {
            blocks: block_names
                .iter()
                .enumerate()
                .map(|(index, name)| (name.clone(), BlockId::from_index(index as u16)))
                .collect(),
            items: item_names
                .iter()
                .enumerate()
                .map(|(index, name)| (name.clone(), ItemId::from_index(index as u16)))
                .collect(),
            mobs: HashMap::new(),
        }
    }

    /// These names, with the kinds of mobs numbered `kind_names` (`mobs::number_kinds`).
    pub fn with_mobs(mut self, kind_names: &[String]) -> Self {
        for (index, name) in kind_names.iter().enumerate() {
            let kind = super::mobs::kind_at(index);
            if !matches!(kind, MobKind::Pack(_)) {
                self.mobs.insert(format!("{kind:?}"), kind);
            }
            self.mobs.insert(name.clone(), kind);
        }
        self
    }

    pub fn mob(&self, field: &str, name: &str) -> Result<MobKind, String> {
        self.mobs
            .get(canonical_name(name))
            .copied()
            .ok_or_else(|| format!("{field}: no mob is named \"{name}\""))
    }

    pub fn block(&self, field: &str, name: &str) -> Result<BlockId, String> {
        self.blocks
            .get(canonical_name(name))
            .copied()
            .ok_or_else(|| format!("{field}: no block is named \"{name}\""))
    }

    pub fn item(&self, field: &str, name: &str) -> Result<ItemId, String> {
        self.items
            .get(canonical_name(name))
            .copied()
            .ok_or_else(|| format!("{field}: no item is named \"{name}\""))
    }

    /// Makes the aliases of the definitions of `files` name what they are written on, an alias
    /// of a block also the item of its name, and returns them: those of the blocks, then those
    /// of the items. An alias is a name no block, or no item, has.
    fn add_aliases(
        &mut self,
        files: &[(PathBuf, ContentFile)],
    ) -> Result<(BTreeMap<String, BlockId>, BTreeMap<String, ItemId>), ContentError> {
        let mut block_aliases = BTreeMap::new();
        let mut item_aliases = BTreeMap::new();
        for (path, file) in files {
            let fail = |kind: &str, name: &str, reason: String| ContentError {
                file: path.clone(),
                reason: format!("{kind} \"{name}\": aliases: {reason}"),
            };
            for (name, def) in &file.blocks.0 {
                for alias in def.aliases.iter().flatten() {
                    let fail = |reason: String| fail("block", name, reason);
                    let block = self.block("name", name).map_err(fail)?;
                    if !is_content_name(alias) {
                        return Err(fail(format!(
                            "\"{alias}\" is not words in lowercase joined by _"
                        )));
                    }
                    if canonical_name(alias) != alias {
                        return Err(fail(format!(
                            "\"{alias}\" is of the base game: it is written bare"
                        )));
                    }
                    if self.blocks.insert(alias.clone(), block).is_some() {
                        return Err(fail(format!("\"{alias}\" already names a block")));
                    }
                    block_aliases.insert(alias.clone(), block);
                    if let Some(&item) = self.items.get(name) {
                        if self.items.insert(alias.clone(), item).is_some() {
                            return Err(fail(format!("\"{alias}\" already names an item")));
                        }
                        item_aliases.insert(alias.clone(), item);
                    }
                }
            }
            for (name, def) in &file.items.0 {
                for alias in def.aliases.iter().flatten() {
                    let fail = |reason: String| fail("item", name, reason);
                    let item = self.item("name", name).map_err(fail)?;
                    if !is_content_name(alias) {
                        return Err(fail(format!(
                            "\"{alias}\" is not words in lowercase joined by _"
                        )));
                    }
                    if canonical_name(alias) != alias {
                        return Err(fail(format!(
                            "\"{alias}\" is of the base game: it is written bare"
                        )));
                    }
                    if self.items.insert(alias.clone(), item).is_some() {
                        return Err(fail(format!("\"{alias}\" already names an item")));
                    }
                    item_aliases.insert(alias.clone(), item);
                }
            }
        }
        Ok((block_aliases, item_aliases))
    }
}

/// Completes each block definition `like` another from that one, itself completed first.
fn complete_likes(files: &mut [(PathBuf, ContentFile)]) -> Result<(), ContentError> {
    let defs: HashMap<String, BlockDef> = files
        .iter()
        .flat_map(|(_, file)| file.blocks.0.iter().cloned())
        .collect();
    for (path, file) in files.iter_mut() {
        for (name, def) in &mut file.blocks.0 {
            if def.like.is_some() {
                *def = completed(std::mem::take(def), &defs, &mut vec![name.clone()]).map_err(
                    |reason| ContentError {
                        file: path.clone(),
                        reason: format!("block \"{name}\": {reason}"),
                    },
                )?;
            }
        }
    }
    Ok(())
}

/// `def` completed from the block it is `like`, of `defs`, `chain` the blocks met on the way.
fn completed(
    def: BlockDef,
    defs: &HashMap<String, BlockDef>,
    chain: &mut Vec<String>,
) -> Result<BlockDef, String> {
    let Some(like) = def.like.clone() else {
        return Ok(def);
    };
    if chain.contains(&like) {
        return Err(format!(
            "like: {} is like {like} again",
            chain.join(" is like ")
        ));
    }
    let base = defs
        .get(&like)
        .ok_or_else(|| format!("like: no block is named \"{like}\""))?;
    chain.push(like);
    let base = completed(base.clone(), defs, chain)?;
    Ok(def.or_like(&base))
}

/// What the game cannot run with in the properties of a block, named as the files name them.
fn check_block(props: &BlockProps) -> Result<(), String> {
    if props.light_emission > MAX_LIGHT {
        return Err(format!(
            "light {} is above {MAX_LIGHT}",
            props.light_emission
        ));
    }
    if props
        .light_opacity
        .is_some_and(|opacity| opacity > MAX_LIGHT)
    {
        return Err(format!("opacity is above {MAX_LIGHT}"));
    }
    let form = props.palette.map(|palette| palette.form);
    if props.toggled.is_some() && !form.is_some_and(Form::opens) {
        return Err("toggled: only a door, a trapdoor or a gate opens and shuts".to_string());
    }
    if props.door_top.is_some()
        && form
            != Some(Form::Door {
                top: false,
                open: false,
            })
    {
        return Err("top: only the lower half of a shut door has a top".to_string());
    }
    for (field, hitbox) in [("collision", props.hitbox), ("outline", props.ray_hitbox)] {
        if let BlockHitbox::Aabb(Aabb3d { min, max }) = hitbox {
            let inside =
                min.cmpge(Vec3A::ZERO).all() && max.cmple(BOX_TOP).all() && min.cmple(max).all();
            if !inside {
                return Err(format!(
                    "{field} is not a box inside the cell (0 to 1, up to 1.5 high)"
                ));
            }
        }
    }
    Ok(())
}

/// What the game cannot run with in the properties of an item, named as the files name them.
fn check_item(props: &ItemProps) -> Result<(), String> {
    if props.max_stack == 0 {
        return Err("stack 0: a stack holds at least 1".to_string());
    }
    Ok(())
}

/// One content file.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct ContentFile {
    #[serde(default)]
    pub blocks: Named<BlockDef>,
    #[serde(default)]
    pub items: Named<ItemDef>,
    /// The families of items, by name, each a list of item names (`recipes`).
    #[serde(default)]
    pub tags: Named<TagDef>,
    #[serde(default)]
    pub recipes: Vec<RecipeDef>,
    /// `(input, output)`: what a furnace makes of an item, or of each item of a `#tag`.
    #[serde(default)]
    pub smelting: Vec<(String, String)>,
    /// How many ticks an item, or each item of a `#tag`, burns in a furnace.
    #[serde(default)]
    pub fuel: Named<FuelDef>,
    /// What a still makes of an item, or of each item of a `#tag` (`distilling`).
    #[serde(default)]
    pub distilling: Vec<DistillingDef>,
    /// Definitions written once for each member of a list (`families`).
    #[serde(default)]
    pub families: Vec<FamilyDef>,
    /// The kinds of mobs, by name (`mobs`).
    #[serde(default)]
    pub mobs: Named<MobDef>,
    /// The biomes of the Atlas set, by key (`biomes`).
    #[serde(default)]
    pub biomes: Named<BiomeFileDef>,
    /// The shapes of trees the biomes of the Atlas set grow, by key (`trees`).
    #[serde(default)]
    pub trees: Named<TreeFileDef>,
}

/// What a block of the palette is (`Palette`), its base and its item named as in the files.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct PaletteDef {
    pub form: Form,
    pub base: String,
    pub item: String,
}

/// The definition of a block in a file: each field the file leaves out takes its default.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct BlockDef {
    /// The name the block and its item are shown under, by language.
    #[serde(default, deserialize_with = "present")]
    pub name: Option<NameDef>,
    /// The block whose definition this one takes each field it leaves out from, but its name
    /// and its aliases.
    #[serde(default, deserialize_with = "present")]
    pub like: Option<String>,
    /// The other names the block is found by, its former ones: those of a world's list, of a
    /// RON file and of the commands. Its item, if it has one of its name, is found by them too.
    #[serde(default, deserialize_with = "present")]
    pub aliases: Option<Vec<String>>,
    /// `palette`: what the block is, if it is one of the palette. None by default.
    #[serde(default, deserialize_with = "present")]
    pub palette: Option<PaletteDef>,
    /// `visibility`: `Solid` (the default), `Transparent`, `Liquid` or `Decoration`.
    #[serde(default, deserialize_with = "present")]
    pub look: Option<BlockTransparency>,
    /// `light_emission`, 0 by default.
    #[serde(default, deserialize_with = "present")]
    pub light: Option<u8>,
    /// `light_opacity`. By default, from `look`: none goes through a solid block, a decoration
    /// and a glass take 0, and the other blocks 1.
    #[serde(default, deserialize_with = "present")]
    pub opacity: Option<u8>,
    /// `hardness`: Minecraft's, stone 1.5, which makes the break time with each tool
    /// (`BlockId::break_hits`). A block without it cannot be broken.
    #[serde(default, deserialize_with = "present")]
    pub hardness: Option<f32>,
    /// `blast_resistance`: how hard a blast breaks through the block, as Minecraft's (stone 6,
    /// dirt 0.5). By default its hardness: a block without one, as bedrock and the liquids,
    /// stops every blast, and so does one of `BLAST_PROOF` or more, as obsidian.
    #[serde(default, deserialize_with = "present")]
    pub blast: Option<f32>,
    /// `density`: how heavy a block of it is against a block of water (1), which makes a
    /// vehicle built of it float or sink (`vehicles::mass`). By default from what the block is
    /// (`default_density`).
    #[serde(default, deserialize_with = "present")]
    pub density: Option<f32>,
    /// `faster_tools`: the tools that mine the block faster. None by default.
    #[serde(default, deserialize_with = "present")]
    pub tools: Option<Vec<ToolKind>>,
    /// `required_tool`: `(kind: Pickaxe, level: 1)`. None by default.
    #[serde(default, deserialize_with = "present")]
    pub needs_tool: Option<RequiredTool>,
    /// `drops`: `(chance, "item", count)`, the item named as the commands name it. By default
    /// the item of the block's name, if there is one.
    #[serde(default, deserialize_with = "present")]
    pub drops: Option<Vec<(u32, String, u32)>>,
    /// `hitbox`: `FullBlock` (the default), `None` or `Aabb((min: .., max: ..))`.
    #[serde(default, deserialize_with = "present")]
    pub collision: Option<BlockHitbox>,
    /// `ray_hitbox`, the box aimed at; `collision` by default.
    #[serde(default, deserialize_with = "present")]
    pub outline: Option<BlockHitbox>,
    /// `usable`, false by default, as the four below.
    #[serde(default, deserialize_with = "present")]
    pub usable: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub replaceable: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub tall: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub glass: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub container: Option<bool>,
    /// `submerged`: the block grows under water, which fills the rest of its cell.
    #[serde(default, deserialize_with = "present")]
    pub submerged: Option<bool>,
    /// `hangs`: the block hangs from the one above it.
    #[serde(default, deserialize_with = "present")]
    pub hangs: Option<bool>,
    /// `cushion`: a player who lands on the block takes no fall damage. False by default.
    #[serde(default, deserialize_with = "present")]
    pub cushion: Option<bool>,
    /// `climb`: the block is climbed as a ladder. False by default.
    #[serde(default, deserialize_with = "present")]
    pub climb: Option<bool>,
    /// `bounce`: a player who lands on the block is thrown back up, unless it sneaks. False by
    /// default.
    #[serde(default, deserialize_with = "present")]
    pub bounce: Option<bool>,
    /// `portal_proof`: no portal opens on the block, though it is solid and full. False by
    /// default.
    #[serde(default, deserialize_with = "present")]
    pub portal_proof: Option<bool>,
    /// `behaviour`: `None` (the default) or `Furnace(lit: false)`.
    #[serde(default, deserialize_with = "present")]
    pub behaviour: Option<Behaviour>,
    /// `sapling`: the item the leaves sometimes drop. None by default.
    #[serde(default, deserialize_with = "present")]
    pub sapling: Option<String>,
    /// `soil`: the blocks this one may be planted on, if it only stands on some.
    #[serde(default, deserialize_with = "present")]
    pub soil: Option<Vec<String>>,
    /// `toggled`: for a door, a trapdoor or a gate, the block it becomes once opened or shut.
    #[serde(default, deserialize_with = "present")]
    pub toggled: Option<String>,
    /// `door_top`: for the lower half of a shut door, its top half, placed above it.
    #[serde(default, deserialize_with = "present")]
    pub top: Option<String>,
    /// `hardens`: the block this one becomes where water touches it.
    #[serde(default, deserialize_with = "present")]
    pub hardens: Option<String>,
    /// The `shape` of `look`: `Cube` by default.
    #[serde(default, deserialize_with = "present")]
    pub shape: Option<Shape>,
    /// The textures of the faces: by default, the texture of the block's name (`OakLog` for
    /// `oak_log`) on every face.
    #[serde(default, deserialize_with = "present")]
    pub faces: Option<FacesDef>,
    /// The texture drawn over the sides, see `Look::overlay`.
    #[serde(default, deserialize_with = "present")]
    pub overlay: Option<String>,
    /// `None` (the default), `Grass`, `Foliage`, `Green` or `Water`.
    #[serde(default, deserialize_with = "present")]
    pub tint: Option<Tint>,
    /// `None` (the default), `Whole` or `Top`.
    #[serde(default, deserialize_with = "present")]
    pub sway: Option<Sway>,
    /// The loop the block is heard by, `sounds/<name>.ogg`. None by default.
    #[serde(default, deserialize_with = "present")]
    pub ambience: Option<String>,
    /// `power: (watts, capacity, cost)`: what an electrical block makes, draws or stores, in W
    /// and kJ (`world::power::specs`). By default its kind's.
    #[serde(default, deserialize_with = "present")]
    pub power: Option<PowerDef>,
}

/// The textures of the faces of a block, each by its name in the textures: `all` for every
/// face, `sides` for the four around, then each face for itself.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct FacesDef {
    #[serde(default, deserialize_with = "present")]
    pub all: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub sides: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub top: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub bottom: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub front: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub back: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub left: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub right: Option<String>,
}

impl FacesDef {
    /// The texture of each face, in the order of `Look::faces`, `own` where nothing is given.
    fn resolve(self, own: &str) -> [String; 6] {
        let Self {
            all,
            sides,
            top,
            bottom,
            front,
            back,
            left,
            right,
        } = self;
        let all = all.unwrap_or_else(|| own.to_string());
        let sides = sides.unwrap_or_else(|| all.clone());
        [
            top.unwrap_or_else(|| all.clone()),
            bottom.unwrap_or(all),
            front.unwrap_or_else(|| sides.clone()),
            back.unwrap_or_else(|| sides.clone()),
            left.unwrap_or_else(|| sides.clone()),
            right.unwrap_or(sides),
        ]
    }
}

/// The light a block of `visibility` lets through when its file does not say: see
/// `BlockId::light_opacity`.
fn default_opacity(visibility: BlockTransparency, glass: bool) -> Option<u8> {
    match visibility {
        BlockTransparency::Solid => None,
        BlockTransparency::Decoration => Some(0),
        BlockTransparency::Transparent if glass => Some(0),
        BlockTransparency::Transparent | BlockTransparency::Liquid => Some(1),
    }
}

/// What a block of `name` drops when its file does not say: the item of its name, if any.
/// The density of a block in hundredths of water's, as `BlockProps::density` holds it.
fn density_hundredths(density: f32) -> Result<u16, String> {
    let hundredths = (density * 100.0).round();
    if !(1.0..=u16::MAX as f32).contains(&hundredths) {
        return Err(format!(
            "density {density}: it goes from 0.01 to {} (water is 1)",
            u16::MAX as f32 / 100.0
        ));
    }
    Ok(hundredths as u16)
}

/// The density of a block whose file gives none, in hundredths of water's, from what it is:
/// glass 2.5, wood (mined faster with an axe) 0.6, stone (a pickaxe) 2.4, earth and sand (a
/// shovel) 1.6, and the rest (wool, leaves, plants, decorations) 0.3. Metals and the other
/// heavy or light blocks name theirs.
fn default_density(visibility: BlockTransparency, glass: bool, tools: &[ToolKind]) -> u16 {
    if glass {
        250
    } else if tools.contains(&ToolKind::Axe) {
        60
    } else if tools.contains(&ToolKind::Pickaxe) {
        240
    } else if tools.contains(&ToolKind::Shovel) {
        160
    } else if visibility == BlockTransparency::Liquid {
        100
    } else {
        30
    }
}

/// The hardness of a block in hundredths, as `BlockProps::hardness` holds it.
fn hundredths(hardness: f32) -> Result<u16, String> {
    let hundredths = (hardness * 100.0).round();
    if !(0.0..=f32::from(u16::MAX)).contains(&hundredths) {
        return Err(format!(
            "hardness {hardness}: it goes from 0 (broken at once) to {}",
            u16::MAX / 100
        ));
    }
    Ok(hundredths as u16)
}

/// The blast resistance of a block in hundredths, as `BlockProps::blast_resistance` holds it,
/// from the one its file gives or else its hardness: `None`, which no blast breaks, for a block
/// with neither, or with one of `BLAST_PROOF` or more.
fn blast_resistance(blast: Option<f32>) -> Result<Option<u16>, String> {
    match blast {
        Some(blast) if !(0.0..).contains(&blast) => Err(format!(
            "blast {blast}: it goes from 0 (blown away by anything) up"
        )),
        Some(blast) if blast < crate::world::explosion::BLAST_PROOF => {
            Ok(Some((blast * 100.0).round() as u16))
        }
        _ => Ok(None),
    }
}

fn default_drops(name: &str, names: &Names) -> Vec<(u32, ItemId, u32)> {
    names
        .items
        .get(name)
        .map(|&item| vec![(1, item, 1)])
        .unwrap_or_default()
}

impl BlockDef {
    /// Whether the block `name` is the top of a door, or a door, a trapdoor or a gate open, which
    /// the item of another block places: it has no item of its own.
    fn is_state_of_another(&self, name: &str) -> bool {
        self.palette.as_ref().is_some_and(|palette| {
            let state = matches!(
                palette.form,
                Form::Door { top: true, .. }
                    | Form::Door { open: true, .. }
                    | Form::Trapdoor { open: true }
                    | Form::FenceGate { open: true }
            );
            state && palette.item != name
        })
    }

    /// The properties of the block `name` this definition gives.
    pub fn build(self, name: &str, names: &Names) -> Result<BlockProps, String> {
        let Self {
            name: _,
            like: _,
            aliases: _,
            palette,
            look,
            light,
            opacity,
            hardness,
            blast,
            density,
            tools,
            needs_tool,
            drops,
            collision,
            outline,
            usable,
            replaceable,
            tall,
            glass,
            container,
            submerged,
            hangs,
            cushion,
            climb,
            bounce,
            portal_proof,
            behaviour,
            sapling,
            soil,
            toggled,
            top,
            hardens,
            shape,
            faces,
            overlay,
            tint,
            sway,
            ambience,
            power,
        } = self;
        names.block("name", name)?;
        let own = pascal_case(name);
        let palette = palette
            .map(|PaletteDef { form, base, item }| {
                Ok::<_, String>(Palette {
                    form,
                    base: names.block("palette", &base)?,
                    item: names.item("palette", &item)?,
                })
            })
            .transpose()?;
        let drops = match drops {
            Some(drops) => drops
                .into_iter()
                .map(|(chance, item, count)| Ok((chance, names.item("drops", &item)?, count)))
                .collect::<Result<Vec<_>, String>>()?,
            None => default_drops(name, names),
        };
        let soil = soil
            .map(|soil| {
                soil.iter()
                    .map(|block| names.block("soil", block))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?;
        let visibility = look.unwrap_or(BlockTransparency::Solid);
        let glass = glass.unwrap_or(false);
        let hitbox = collision.unwrap_or(BlockHitbox::FullBlock);
        let tools = tools.unwrap_or_default();
        let density = match density {
            Some(density) => density_hundredths(density)?,
            None => default_density(visibility, glass, &tools),
        };
        Ok(BlockProps {
            density,
            palette,
            visibility,
            light_opacity: opacity.map_or_else(|| default_opacity(visibility, glass), Some),
            light_emission: light.unwrap_or(0),
            hardness: hardness.map(hundredths).transpose()?,
            blast_resistance: blast_resistance(blast.or(hardness))?,
            faster_tools: tools
                .into_iter()
                .fold(0, |mask, kind| mask | tool_bit(kind)),
            required_tool: needs_tool,
            drops,
            hitbox,
            ray_hitbox: outline.unwrap_or(hitbox),
            flags: [
                (BlockFlags::USABLE, usable),
                (BlockFlags::REPLACEABLE, replaceable),
                (BlockFlags::TALL, tall),
                (BlockFlags::GLASS, Some(glass)),
                (BlockFlags::CONTAINER, container),
                (BlockFlags::SUBMERGED, submerged),
                (BlockFlags::HANGS, hangs),
                (BlockFlags::CUSHION, cushion),
                (BlockFlags::CLIMB, climb),
                (BlockFlags::BOUNCE, bounce),
                (BlockFlags::PORTAL_PROOF, portal_proof),
            ]
            .into_iter()
            .fold(BlockFlags::default(), |mut flags, (flag, on)| {
                flags.set(flag, on.unwrap_or(false));
                flags
            }),
            behaviour: behaviour.unwrap_or_default(),
            sapling: sapling
                .map(|sapling| names.item("sapling", &sapling))
                .transpose()?,
            soil,
            toggled: toggled
                .map(|block| names.block("toggled", &block))
                .transpose()?,
            door_top: top.map(|block| names.block("top", &block)).transpose()?,
            hardens: hardens
                .map(|block| names.block("hardens", &block))
                .transpose()?,
            look: Look {
                shape: shape.unwrap_or_default(),
                faces: faces.unwrap_or_default().resolve(&own),
                overlay,
                tint: tint.unwrap_or_default(),
                sway: sway.unwrap_or_default(),
            },
            ambience,
            power: power
                .map(|def| props_of(&def, names.block("name", name)?.power()))
                .transpose()?,
        })
    }
}

impl Texts for BlockDef {
    fn texts(&mut self, each: &mut dyn FnMut(&mut String)) {
        // every field, so that a new one is not forgotten
        let Self {
            name,
            like,
            aliases,
            palette,
            look: _,
            light: _,
            opacity: _,
            hardness: _,
            blast: _,
            density: _,
            tools: _,
            needs_tool: _,
            drops,
            collision: _,
            outline: _,
            usable: _,
            replaceable: _,
            tall: _,
            glass: _,
            container: _,
            submerged: _,
            hangs: _,
            cushion: _,
            climb: _,
            bounce: _,
            portal_proof: _,
            behaviour: _,
            sapling,
            soil,
            toggled,
            top,
            hardens,
            shape: _,
            faces,
            overlay,
            tint: _,
            sway: _,
            ambience,
            power: _,
        } = self;
        name.texts(each);
        like.texts(each);
        aliases.texts(each);
        if let Some(PaletteDef { base, item, .. }) = palette {
            each(base);
            each(item);
        }
        for (_, item, _) in drops.iter_mut().flatten() {
            each(item);
        }
        sapling.texts(each);
        soil.texts(each);
        toggled.texts(each);
        top.texts(each);
        hardens.texts(each);
        if let Some(FacesDef {
            all,
            sides,
            top,
            bottom,
            front,
            back,
            left,
            right,
        }) = faces
        {
            for face in [all, sides, top, bottom, front, back, left, right] {
                face.texts(each);
            }
        }
        overlay.texts(each);
        ambience.texts(each);
    }
}

impl BlockDef {
    /// This definition, with each field it leaves out taken from `base`, but the name and the
    /// aliases: what `like` gives.
    fn or_like(self, base: &BlockDef) -> BlockDef {
        let Self {
            name,
            like,
            aliases,
            palette,
            look,
            light,
            opacity,
            hardness,
            blast,
            density,
            tools,
            needs_tool,
            drops,
            collision,
            outline,
            usable,
            replaceable,
            tall,
            glass,
            container,
            submerged,
            hangs,
            cushion,
            climb,
            bounce,
            portal_proof,
            behaviour,
            sapling,
            soil,
            toggled,
            top,
            hardens,
            shape,
            faces,
            overlay,
            tint,
            sway,
            ambience,
            power,
        } = self;
        BlockDef {
            name,
            like,
            aliases,
            palette: palette.or_else(|| base.palette.clone()),
            look: look.or(base.look),
            light: light.or(base.light),
            opacity: opacity.or(base.opacity),
            hardness: hardness.or(base.hardness),
            blast: blast.or(base.blast),
            density: density.or(base.density),
            tools: tools.or_else(|| base.tools.clone()),
            needs_tool: needs_tool.or(base.needs_tool),
            drops: drops.or_else(|| base.drops.clone()),
            collision: collision.or(base.collision),
            outline: outline.or(base.outline),
            usable: usable.or(base.usable),
            replaceable: replaceable.or(base.replaceable),
            tall: tall.or(base.tall),
            glass: glass.or(base.glass),
            container: container.or(base.container),
            submerged: submerged.or(base.submerged),
            hangs: hangs.or(base.hangs),
            cushion: cushion.or(base.cushion),
            climb: climb.or(base.climb),
            bounce: bounce.or(base.bounce),
            portal_proof: portal_proof.or(base.portal_proof),
            behaviour: behaviour.or(base.behaviour),
            sapling: sapling.or_else(|| base.sapling.clone()),
            soil: soil.or_else(|| base.soil.clone()),
            toggled: toggled.or_else(|| base.toggled.clone()),
            top: top.or_else(|| base.top.clone()),
            hardens: hardens.or_else(|| base.hardens.clone()),
            shape: shape.or(base.shape),
            faces: faces.or_else(|| base.faces.clone()),
            overlay: overlay.or_else(|| base.overlay.clone()),
            tint: tint.or(base.tint),
            sway: sway.or(base.sway),
            ambience: ambience.or_else(|| base.ambience.clone()),
            power: power.or(base.power),
        }
    }
}

impl Texts for NameDef {
    fn texts(&mut self, each: &mut dyn FnMut(&mut String)) {
        let Self { en, fr } = self;
        en.texts(each);
        fr.texts(each);
    }
}

impl Texts for ItemDef {
    fn texts(&mut self, each: &mut dyn FnMut(&mut String)) {
        // every field, so that a new one is not forgotten
        let Self {
            name,
            aliases,
            stack: _,
            attack_damage: _,
            food_value: _,
            food_effect: _,
            eaten_remains,
            crafting_remains,
            horse_armour: _,
            spawned_mob: _,
            spawned_size: _,
            tool: _,
            durability: _,
            category: _,
            places,
            default_type: _,
            accessory: _,
        } = self;
        name.texts(each);
        aliases.texts(each);
        eaten_remains.texts(each);
        crafting_remains.texts(each);
        places.texts(each);
    }
}

/// The name of a block or an item in each language, as a file writes it: `(en: "Amber", fr:
/// "Ambre")`. A language it leaves out takes the name of the language files.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct NameDef {
    #[serde(default, deserialize_with = "present")]
    pub en: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub fr: Option<String>,
}

impl From<NameDef> for DisplayName {
    fn from(NameDef { en, fr }: NameDef) -> Self {
        Self { en, fr }
    }
}

/// The definition of an item in a file: each field the file leaves out takes its default.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct ItemDef {
    /// The name the item is shown under, by language.
    #[serde(default, deserialize_with = "present")]
    pub name: Option<NameDef>,
    /// The other names the item is found by, as those of a block (`BlockDef::aliases`).
    #[serde(default, deserialize_with = "present")]
    pub aliases: Option<Vec<String>>,
    /// `max_stack`, 64 by default.
    #[serde(default, deserialize_with = "present")]
    pub stack: Option<u32>,
    /// 1 by default.
    #[serde(default, deserialize_with = "present")]
    pub attack_damage: Option<u32>,
    /// `(hunger, saturation)`.
    #[serde(default, deserialize_with = "present")]
    pub food_value: Option<(u8, f32)>,
    /// `(effect, level, ticks)`.
    #[serde(default, deserialize_with = "present")]
    pub food_effect: Option<(EffectKind, u8, u32)>,
    /// The item left in the hand once this one is eaten.
    #[serde(default, deserialize_with = "present")]
    pub eaten_remains: Option<String>,
    /// The item left in the crafting grid once this one is used.
    #[serde(default, deserialize_with = "present")]
    pub crafting_remains: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub horse_armour: Option<u32>,
    /// The kind of mob a spawn egg makes appear, by its name, bare: `GustOwl` or `gust_owl` for a
    /// kind of the engine, `abyss_wyvern` for one of a pack.
    #[serde(default, deserialize_with = "present")]
    pub spawned_mob: Option<MobName>,
    /// The size of the giant a spawn egg of a giant kind makes appear, in blocks
    /// (`crate::world::giants::SIZE_RANGE`): its native size when left out.
    #[serde(default, deserialize_with = "present")]
    pub spawned_size: Option<f32>,
    #[serde(default, deserialize_with = "present")]
    pub tool: Option<Tool>,
    #[serde(default, deserialize_with = "present")]
    pub durability: Option<u32>,
    /// `Blocks` by default.
    #[serde(default, deserialize_with = "present")]
    pub category: Option<ItemCategory>,
    /// The block the item places: by default the block of its name, if there is one.
    #[serde(default, deserialize_with = "present")]
    pub places: Option<String>,
    /// `default_type`, for an item that places no block: `Generic` by default, `Tool(wear:
    /// 0)` for one that wears out.
    #[serde(default, deserialize_with = "present")]
    pub default_type: Option<ItemType>,
    /// The accessory slot the item is worn in and the moves it grants there
    /// (`players::accessories`): `(slot: Passive, grants: [Climb])`.
    #[serde(default, deserialize_with = "present")]
    pub accessory: Option<Accessory>,
}

/// The type of a new stack of an item of `name` whose file does not say: it places the block
/// of its name, if there is one.
fn default_type(name: &str, names: &Names) -> ItemType {
    names
        .blocks
        .get(name)
        .map_or(ItemType::Generic, |&block| ItemType::Block(block))
}

impl ItemDef {
    /// The properties of the item `name` this definition gives.
    pub fn build(self, name: &str, names: &Names) -> Result<ItemProps, String> {
        let Self {
            name: _,
            aliases: _,
            stack,
            attack_damage,
            food_value,
            food_effect,
            eaten_remains,
            crafting_remains,
            horse_armour,
            spawned_mob,
            spawned_size,
            tool,
            durability,
            category,
            places,
            default_type: given_type,
            accessory,
        } = self;
        let default_type = match (places, given_type) {
            (Some(_), Some(_)) => {
                return Err("places and default_type: an item has one type".to_string())
            }
            (Some(block), None) => ItemType::Block(names.block("places", &block)?),
            (None, Some(ItemType::Block(_))) => {
                return Err("default_type: a block is given by places".to_string())
            }
            (None, Some(given)) => given,
            (None, None) => default_type(name, names),
        };
        let spawned_mob = spawned_mob
            .map(|MobName(name)| names.mob("spawned_mob", &name))
            .transpose()?;
        if let Some(size) = spawned_size {
            let range = crate::world::giants::SIZE_RANGE;
            if spawned_mob.is_none_or(|kind| !kind.is_giant()) {
                return Err("spawned_size: only an egg of a giant kind has one".to_string());
            }
            if !range.contains(&size) {
                return Err(format!(
                    "spawned_size {size}: from {} to {} blocks",
                    range.start(),
                    range.end()
                ));
            }
        }
        if let Some(accessory) = &accessory {
            check_accessory(accessory, stack)?;
        }
        Ok(ItemProps {
            max_stack: stack.unwrap_or(64),
            attack_damage: attack_damage.unwrap_or(1),
            food_value,
            food_effect,
            eaten_remains: eaten_remains
                .map(|item| names.item("eaten_remains", &item))
                .transpose()?,
            crafting_remains: crafting_remains
                .map(|item| names.item("crafting_remains", &item))
                .transpose()?,
            horse_armour,
            spawned_mob,
            spawned_size,
            tool,
            durability,
            category: category.unwrap_or(ItemCategory::Blocks),
            default_type,
            accessory,
            placeholder: false,
        })
    }
}

/// An accessory is worn alone in its slot, and grants each of its moves once.
fn check_accessory(accessory: &Accessory, stack: Option<u32>) -> Result<(), String> {
    if stack != Some(1) {
        return Err("accessory: an accessory is worn alone, give it stack: 1".to_string());
    }
    if accessory.grants.is_empty() {
        return Err("accessory: it grants no move".to_string());
    }
    for (index, granted) in accessory.grants.iter().enumerate() {
        if accessory.grants[..index].contains(granted) {
            return Err(format!("accessory: {granted:?} granted twice"));
        }
    }
    Ok(())
}

/// A field the file writes: `light: 10` is `Some(10)`, a field it leaves out `None`.
/// The name of a kind of mob, written bare in the files (`spawned_mob: abyss_wyvern`), as the
/// variants of `MobKind` are.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct MobName(pub String);

impl<'de> Deserialize<'de> for MobName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // read as a unit variant of an enum whose variants are any names, which RON writes bare
        struct Bare;
        impl<'de> Visitor<'de> for Bare {
            type Value = MobName;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("the name of a kind of mob, bare, as Fox or abyss_wyvern")
            }
            fn visit_enum<A: de::EnumAccess<'de>>(self, data: A) -> Result<MobName, A::Error> {
                let (name, variant): (Ident, _) = data.variant()?;
                de::VariantAccess::unit_variant(variant)?;
                Ok(MobName(name.0))
            }
        }
        deserializer.deserialize_enum("MobName", &[], Bare)
    }
}

/// A name written bare.
struct Ident(String);

impl<'de> Deserialize<'de> for Ident {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Name;
        impl Visitor<'_> for Name {
            type Value = Ident;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a name")
            }
            fn visit_str<E: de::Error>(self, name: &str) -> Result<Ident, E> {
                Ok(Ident(name.to_string()))
            }
        }
        deserializer.deserialize_identifier(Name)
    }
}

/// An optional field written plainly: `watts: 400`, not `watts: Some(400)`.
pub(crate) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

/// What a kind of definition is called in the errors.
pub(super) trait Kind {
    const KIND: &'static str;
}

impl Kind for BlockDef {
    const KIND: &'static str = "block";
}

impl Kind for ItemDef {
    const KIND: &'static str = "item";
}

/// The definitions of a file by name, in the order of the file. An error in one names it, and
/// so does a name written twice.
pub(super) struct Named<T>(pub Vec<(String, T)>);

impl<T> Default for Named<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, T: Deserialize<'de> + Kind> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NamedVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de> + Kind> Visitor<'de> for NamedVisitor<T> {
            type Value = Named<T>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "a map of {} names to their definitions", T::KIND)
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Named<T>, A::Error> {
                let mut entries: Vec<(String, T)> = Vec::new();
                while let Some(name) = map.next_key::<String>()? {
                    let value = map.next_value::<T>().map_err(|err| {
                        de::Error::custom(format!("{} \"{name}\": {err}", T::KIND))
                    })?;
                    if entries.iter().any(|(other, _)| *other == name) {
                        return Err(de::Error::custom(format!(
                            "{} \"{name}\" is written twice",
                            T::KIND
                        )));
                    }
                    entries.push((name, value));
                }
                Ok(Named(entries))
            }
        }

        deserializer.deserialize_map(NamedVisitor(PhantomData))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The content files of the game, in the source tree.
    /// The names numbered after the `engine` first ones of `game`, with `added`, by name: the
    /// blocks or items the game's files add, beside those of the engine.
    pub fn beyond_engine(game: &[String], engine: usize, added: &[&str]) -> Vec<String> {
        let mut names: Vec<String> = game[engine..].to_vec();
        names.extend(added.iter().map(|name| name.to_string()));
        names.sort();
        names
    }

    pub fn game_folder() -> PathBuf {
        crate::paths::source_assets().join("content/rustcraft")
    }

    /// A copy of the content files of the game, in which the entry of each `(name, entry)` of
    /// `edits` is replaced: the first entry of that name, a block's before an item's.
    pub fn edited_game_folder(edits: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        // its content files and its manifest, which says which module owns each file
        let mut texts: Vec<(PathBuf, String)> = std::fs::read_dir(game_folder())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.extension().is_some_and(|ext| ext == "ron")
                    || path.file_name().is_some_and(is_manifest_file)
            })
            .map(|path| {
                let text = std::fs::read_to_string(&path).unwrap();
                (dir.path().join(path.file_name().unwrap()), text)
            })
            .collect();
        texts.sort();
        for (name, entry) in edits {
            let key = format!("\"{name}\": ");
            let (text, start) = texts
                .iter_mut()
                .find_map(|(_, text)| {
                    let start = text
                        .lines()
                        .find(|line| line.trim_start().starts_with(&key))?;
                    let start = start.as_ptr() as usize - text.as_ptr() as usize;
                    Some((text, start))
                })
                .unwrap_or_else(|| panic!("no entry \"{name}\""));
            let end = start + text[start..].find('\n').unwrap();
            let indent = text[start..].len() - text[start..].trim_start().len();
            text.replace_range(start + indent..end, &format!("{key}{entry},"));
        }
        for (path, text) in texts {
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    /// A folder holding `files`, by name and text.
    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        dir
    }

    fn load(files: &[(&str, &str)]) -> Result<Content, ContentError> {
        Content::load(folder(files).path())
    }

    #[test]
    fn the_content_files_of_the_game_load() {
        if let Err(err) = Content::load(&game_folder()) {
            panic!("{err}");
        }
    }

    #[test]
    fn no_folder_and_a_folder_short_of_a_block_are_refused() {
        assert!(Content::load(Path::new("/no/such/folder")).is_err());
        let error = load(&[("empty.ron", "()")]).unwrap_err();
        assert!(error.to_string().contains("defined in no file"), "{error}");
    }

    #[test]
    fn an_edited_definition_changes_the_properties_it_names_and_only_those() {
        let game = Content::load(&game_folder()).unwrap();
        let folder = edited_game_folder(&[
            (
                "torch",
                "(look: Decoration, light: 9, hardness: 0.0, collision: None, \
                 outline: Aabb((min: (0.35, 0, 0.35), max: (0.65, 0.6, 0.65))), shape: Torch)",
            ),
            (
                "stone",
                r#"(hardness: 20.0, tools: [Pickaxe, Shovel], drops: [(1, "gravel", 2)],
                    needs_tool: (kind: Shovel, level: 2), look: Decoration)"#,
            ),
            (
                "apple",
                "(stack: 16, food_value: (2, 1.5), category: Nature, default_type: Generic)",
            ),
        ]);
        let content = Content::load(folder.path()).unwrap();

        let torch = content.block(BlockId::Torch);
        assert_eq!(torch.light_emission, 9);
        assert_eq!(
            BlockProps {
                light_emission: game.block(BlockId::Torch).light_emission,
                ray_hitbox: game.block(BlockId::Torch).ray_hitbox,
                ..torch.clone()
            },
            *game.block(BlockId::Torch)
        );
        let stone = content.block(BlockId::Stone);
        assert_eq!(stone.hardness, Some(2000));
        assert_eq!(
            stone.faster_tools,
            tool_bit(ToolKind::Pickaxe) | tool_bit(ToolKind::Shovel)
        );
        assert_eq!(stone.drops, vec![(1, ItemId::Gravel, 2)]);
        assert_eq!(
            stone.required_tool,
            Some(RequiredTool {
                kind: ToolKind::Shovel,
                level: 2
            })
        );
        assert_eq!(stone.visibility, BlockTransparency::Decoration);
        // from the look, as it is not given
        assert_eq!(stone.light_opacity, Some(0));
        let apple = content.item(ItemId::Apple);
        assert_eq!(apple.max_stack, 16);
        assert_eq!(apple.food_value, Some((2, 1.5)));

        // and the blocks like the stone, which take what their files leave out from it
        let touched: Vec<BlockId> = BlockId::ENGINE
            .into_iter()
            .filter(|&id| content.block(id) != game.block(id))
            .collect();
        assert_eq!(
            touched,
            [
                BlockId::Stone,
                BlockId::Torch,
                BlockId::StoneSlab,
                BlockId::StoneStairs,
                BlockId::StoneLowWall,
                BlockId::PolishedStone,
                BlockId::ChiseledStone,
            ]
        );
        let slab = content.block(BlockId::StoneSlab);
        assert_eq!(slab.required_tool, stone.required_tool);
        assert_eq!(slab.drops, game.block(BlockId::StoneSlab).drops);
        assert_eq!(content.items.len(), game.items.len());
        assert!(!content.same_properties(&game));
        assert!(!content.draws_like(&game), "the torch gives less light");
    }

    #[test]
    fn a_property_only_change_draws_like_before() {
        let folder = edited_game_folder(&[("dirt", "(hardness: 50.0, tools: [Shovel])")]);
        let content = Content::load(folder.path()).unwrap();
        assert!(content.draws_like(&Content::load(&game_folder()).unwrap()));
    }

    #[test]
    fn the_defaults_of_a_definition() {
        let game = Content::load(&game_folder()).unwrap();
        let names = Names::new(&game.block_names, &game.item_names);
        let dirt = BlockDef::default().build("dirt", &names).unwrap();
        assert_eq!(dirt.visibility, BlockTransparency::Solid);
        assert_eq!(dirt.light_opacity, None);
        assert_eq!(dirt.hardness, None);
        assert_eq!(dirt.drops, vec![(1, ItemId::Dirt, 1)]);
        assert_eq!(dirt.hitbox, BlockHitbox::FullBlock);
        assert_eq!(dirt.ray_hitbox, BlockHitbox::FullBlock);
        let water = BlockDef::default().build("water", &names).unwrap();
        assert_eq!(water.drops, vec![], "no item is named water");
        let leaves = BlockDef {
            look: Some(BlockTransparency::Transparent),
            collision: Some(BlockHitbox::None),
            ..Default::default()
        }
        .build("oak_leaves", &names)
        .unwrap();
        assert_eq!(leaves.light_opacity, Some(1));
        assert_eq!(leaves.ray_hitbox, BlockHitbox::None);

        let dirt = ItemDef::default().build("dirt", &names).unwrap();
        assert_eq!(dirt.max_stack, 64);
        assert_eq!(dirt.attack_damage, 1);
        assert_eq!(dirt.category, ItemCategory::Blocks);
        assert_eq!(dirt.default_type, ItemType::Block(BlockId::Dirt));
        let stick = ItemDef::default().build("stick", &names).unwrap();
        assert_eq!(stick.default_type, ItemType::Generic);
    }

    #[test]
    fn an_accessory_is_worn_alone_and_grants_each_of_its_moves_once() {
        use crate::players::accessories::{AccessoryMove, AccessorySlot};
        let game = Content::load(&game_folder()).unwrap();
        let names = Names::new(&game.block_names, &game.item_names);
        let item = |text: &str| {
            let def: ItemDef = ron::de::from_str(text).unwrap();
            def.build("stick", &names)
        };
        let worn = item("(stack: 1, accessory: (slot: Passive, grants: [Roll, Mantle]))").unwrap();
        let accessory = worn.accessory.unwrap();
        assert_eq!(accessory.slot, AccessorySlot::Passive);
        assert_eq!(
            accessory.grants,
            [AccessoryMove::Roll, AccessoryMove::Mantle]
        );
        assert!(item("(stack: 1)").unwrap().accessory.is_none());
        for (text, reason) in [
            ("(accessory: (slot: Back, grants: [Glide]))", "stack: 1"),
            (
                "(stack: 2, accessory: (slot: Back, grants: [Glide]))",
                "stack: 1",
            ),
            (
                "(stack: 1, accessory: (slot: Active, grants: []))",
                "no move",
            ),
            (
                "(stack: 1, accessory: (slot: Active, grants: [Blink, Blink]))",
                "twice",
            ),
        ] {
            let refused = item(text).unwrap_err();
            assert!(refused.contains(reason), "{text}: {refused}");
        }
        assert!(ron::de::from_str::<ItemDef>("(accessory: (slot: Belt, grants: [Roll]))").is_err());
    }

    #[test]
    fn the_look_of_a_block_reads_its_faces_from_the_widest_to_the_narrowest() {
        let game = Content::load(&game_folder()).unwrap();
        let names = Names::new(&game.block_names, &game.item_names);
        let def: BlockDef = ron::de::from_str(
            r#"(faces: (all: "A", sides: "S", front: "F", top: "T"), shape: Flora,
                tint: Foliage, sway: Top, overlay: "O")"#,
        )
        .unwrap();
        let look = def.build("dirt", &names).unwrap().look;
        assert_eq!(look.faces, ["T", "A", "F", "S", "S", "S"].map(String::from));
        assert_eq!(look.shape, Shape::Flora);
        assert_eq!(look.tint, Tint::Foliage);
        assert_eq!(look.sway, Sway::Top);
        assert_eq!(look.overlay.as_deref(), Some("O"));

        let plain = BlockDef::default().build("oak_log", &names).unwrap().look;
        assert_eq!(plain.faces, ["OakLog"; 6].map(String::from));
        assert_eq!(plain.shape, Shape::Cube);
        assert_eq!(
            (plain.tint, plain.sway, plain.overlay),
            (Tint::None, Sway::None, None)
        );
    }

    #[test]
    fn the_flags_and_the_behaviour_of_the_game_blocks() {
        let game = Content::load(&game_folder()).unwrap();
        let flagged = |flag: BlockFlags| -> Vec<BlockId> {
            BlockId::ENGINE
                .into_iter()
                .filter(|id| game.block(*id).flags.contains(flag))
                .collect()
        };
        assert_eq!(
            flagged(BlockFlags::SUBMERGED),
            [BlockId::Kelp, BlockId::Seagrass]
        );
        assert_eq!(flagged(BlockFlags::HANGS), [BlockId::CaveVine]);
        assert_eq!(flagged(BlockFlags::CLIMB), [BlockId::Ladder]);
        assert!(flagged(BlockFlags::CUSHION).is_empty());
        assert_eq!(flagged(BlockFlags::BOUNCE), [BlockId::BounceMushroomCap]);
        assert_eq!(
            flagged(BlockFlags::CONTAINER),
            [
                BlockId::Chest,
                BlockId::Barrel,
                BlockId::Ejector,
                BlockId::Funnel
            ]
        );
        let furnaces: Vec<_> = BlockId::ENGINE
            .into_iter()
            .filter_map(|id| match game.block(id).behaviour {
                Behaviour::Furnace { lit } => Some((id, lit)),
                Behaviour::None | Behaviour::Scripted => None,
            })
            .collect();
        assert_eq!(
            furnaces,
            [(BlockId::Furnace, false), (BlockId::LitFurnace, true)]
        );
    }

    #[test]
    fn a_new_collision_box_draws_otherwise() {
        let folder = edited_game_folder(&[(
            "lantern",
            "(look: Decoration, light: 15, hardness: 8.0, tools: [Pickaxe], shape: Box, \
             collision: Aabb((min: (0.25, 0, 0.25), max: (0.75, 0.5, 0.75))))",
        )]);
        let content = Content::load(folder.path()).unwrap();
        assert!(!content.draws_like(&Content::load(&game_folder()).unwrap()));
    }

    #[test]
    fn a_new_look_draws_otherwise() {
        let folder =
            edited_game_folder(&[("dirt", "(hardness: 10.0, tools: [Shovel], tint: Grass)")]);
        let content = Content::load(folder.path()).unwrap();
        assert!(!content.draws_like(&Content::load(&game_folder()).unwrap()));
    }

    /// The error of a bad file names the file and the block or item, and nothing is loaded.
    #[test]
    fn a_bad_file_is_refused_with_its_name_and_its_key() {
        let cases = [
            (r#"(blocks: {"torch": (light: 20)})"#, "block \"torch\""),
            (
                r#"(blocks: {"torch": (light_emission: 9)})"#,
                "block \"torch\"",
            ),
            (
                r#"(blocks: {"Tourch": (light: 9)})"#,
                "block \"Tourch\": a name is",
            ),
            (
                r#"(blocks: {"tourch_2": (light: 9)})"#,
                "block \"tourch_2\"",
            ),
            (
                r#"(blocks: {"stone": (hardness: -1.0)})"#,
                "block \"stone\": hardness -1",
            ),
            (
                r#"(blocks: {"stone": (drops: [(1, "gravell", 1)])})"#,
                "block \"stone\": drops: no item is named \"gravell\"",
            ),
            (
                r#"(blocks: {"stone": (drops: [(1, Gravel, 1)])})"#,
                "block \"stone\"",
            ),
            (
                r#"(blocks: {"oak_slab": (palette: (form: Slab, base: "oak", item: "oak_slab"))})"#,
                "block \"oak_slab\": palette: no block is named \"oak\"",
            ),
            (r#"(items: {"apple": (stack: 0)})"#, "item \"apple\""),
            (r#"(items: {"apple": (stack: "many")})"#, "item \"apple\""),
            (
                r#"(items: {"apple": (places: "dirt", default_type: Generic)})"#,
                "item \"apple\"",
            ),
            (
                r#"(blocks: {"glass": (collision: Aabb((min: (0, 0, 0), max: (1, 2.5, 1))))})"#,
                "block \"glass\"",
            ),
            (
                r#"(blocks: {"torch": (light: 1), "torch": (light: 2)})"#,
                "\"torch\" is written twice",
            ),
            (
                r#"(blocks: {"stone": (toggled: "dirt")})"#,
                "block \"stone\": toggled: only a door, a trapdoor or a gate",
            ),
            (
                r#"(blocks: {"stone": (top: "dirt")})"#,
                "block \"stone\": top: only the lower half of a shut door",
            ),
            (
                r#"(blocks: {"sand": (hardens: "no_such_block")})"#,
                "block \"sand\": hardens: no block is named \"no_such_block\"",
            ),
        ];
        for (text, key) in cases {
            let error = load(&[("good.ron", "()"), ("bad.ron", text)]).unwrap_err();
            assert_eq!(error.file.file_name().unwrap(), "bad.ron", "{text}");
            assert!(error.to_string().contains(key), "{text}: {error}");
        }
    }

    /// A copy of the content files of the game, with the file `extra.ron` of `text`.
    pub fn game_folder_with(text: &str) -> tempfile::TempDir {
        let folder = edited_game_folder(&[]);
        std::fs::write(folder.path().join("extra.ron"), text).unwrap();
        folder
    }

    /// A `content/` folder holding a copy of the game's files in `rustcraft/` and each
    /// `(pack, file, text)` of `packs`, with the path of `rustcraft/`.
    pub fn content_with_packs(packs: &[(&str, &str, &str)]) -> (tempfile::TempDir, PathBuf) {
        let game = edited_game_folder(&[]);
        let content = tempfile::tempdir().unwrap();
        let base = content.path().join("rustcraft");
        std::fs::create_dir(&base).unwrap();
        for entry in std::fs::read_dir(game.path()).unwrap() {
            let path = entry.unwrap().path();
            std::fs::copy(&path, base.join(path.file_name().unwrap())).unwrap();
        }
        for (pack, file, text) in packs {
            let folder = content.path().join(pack);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(file), text).unwrap();
        }
        (content, base)
    }

    #[test]
    fn a_pack_beside_the_base_adds_its_blocks_after_the_base() {
        let zeta = r#"(blocks: {"zeta_rock": (like: "stone")})"#;
        let (_content, base) = content_with_packs(&[("zeta", "z.ron", zeta)]);
        let (content, ..) = Content::load_packs(&base, None).unwrap();
        let rock = content
            .block_named("zeta_rock")
            .expect("the block of the pack");
        let game = Content::load(&game_folder()).unwrap();
        assert_eq!(
            rock.index(),
            game.blocks.len(),
            "numbered after every base block"
        );
        assert_eq!(
            content.block(rock).hardness,
            game.block(BlockId::Stone).hardness
        );
        // the base alone knows nothing of the pack
        let (alone, ..) = Content::load_telling(&base, None).unwrap();
        assert_eq!(alone.block_named("zeta_rock"), None);
    }

    #[test]
    fn a_pack_declares_an_accessory_that_grants_a_move_of_the_engine() {
        use crate::players::accessories::{AccessoryMove, AccessorySlot};
        let zeta = r#"(items: {"zeta_crampons": (
            stack: 1, category: Tools, name: (en: "Zeta crampons"),
            accessory: (slot: Passive, grants: [WallKick, Climb]),
        )})"#;
        let (_content, base) = content_with_packs(&[("zeta", "z.ron", zeta)]);
        let (content, ..) = Content::load_packs(&base, None).unwrap();
        let crampons = content
            .item_named("zeta_crampons")
            .expect("the pack's item");
        let accessory = content.item(crampons).accessory.as_ref().unwrap();
        assert_eq!(accessory.slot, AccessorySlot::Passive);
        assert_eq!(
            accessory.grants,
            [AccessoryMove::WallKick, AccessoryMove::Climb]
        );
        // checked as the game's are
        let twice = r#"(items: {"zeta_wings": (stack: 1, accessory: (slot: Back, grants: [Glide, Glide]))})"#;
        let (_content, base) = content_with_packs(&[("zeta", "z.ron", twice)]);
        let error = Content::load_packs(&base, None).unwrap_err();
        assert!(error.file.ends_with("zeta/z.ron"), "{error}");
        assert!(error.reason.contains("twice"), "{error}");
    }

    #[test]
    fn a_block_two_packs_define_is_an_error_naming_both_files() {
        let (_content, base) = content_with_packs(&[
            ("alpha", "a.ron", r#"(blocks: {"twin_rock": ()})"#),
            ("zeta", "z.ron", r#"(blocks: {"twin_rock": ()})"#),
        ]);
        let error = Content::load_packs(&base, None).unwrap_err().to_string();
        assert!(error.contains("alpha/a.ron"), "{error}");
        assert!(error.contains("zeta/z.ron"), "{error}");
        assert!(error.contains("twin_rock"), "{error}");
    }

    #[test]
    fn an_error_in_a_pack_names_its_file() {
        let zeta = r#"(blocks: {"zeta_rock": (light: 99)})"#;
        let (_content, base) = content_with_packs(&[("zeta", "z.ron", zeta)]);
        let error = Content::load_packs(&base, None).unwrap_err();
        assert!(error.file.ends_with("zeta/z.ron"), "{error}");
        assert!(error.reason.contains("zeta_rock"), "{error}");
    }

    #[test]
    fn the_packs_are_the_folders_beside_the_base_in_the_order_of_their_names() {
        let (content, base) =
            content_with_packs(&[("zeta", "z.ron", "()"), ("alpha", "a.ron", "()")]);
        std::fs::write(content.path().join("stray.ron"), "()").unwrap();
        let packs = crate::content::pack_folders(&base);
        assert_eq!(
            packs,
            [
                ("alpha".to_string(), content.path().join("alpha")),
                ("zeta".to_string(), content.path().join("zeta")),
            ]
        );
    }

    #[test]
    fn a_block_only_the_files_define_is_numbered_after_the_engine_by_name() {
        let folder =
            game_folder_with(r#"(blocks: {"glow_moss": (light: 7, hardness: 3.0), "amber": ()})"#);
        let content = Content::load(folder.path()).unwrap();
        let game = Content::load(&game_folder()).unwrap();
        let engine = BlockId::ENGINE.len();
        // numbered after the engine, by name, among the blocks the game's files add
        let blocks = beyond_engine(&game.block_names, engine, &["amber", "glow_moss"]);
        assert_eq!(content.block_names[engine..], blocks[..]);
        let [amber, moss] = ["amber", "glow_moss"].map(|name| {
            let index = engine + blocks.iter().position(|n| n == name).unwrap();
            BlockId::from_index(index as u16)
        });
        assert_eq!(content.blocks.len(), game.blocks.len() + 2);
        assert_eq!(content.block_named("amber"), Some(amber));
        assert_eq!(content.block_named("glow_moss"), Some(moss));
        assert_eq!(content.block_named("stone"), Some(BlockId::Stone));
        assert_eq!(content.block_idents[moss.index()], "GlowMoss");
        let moss_block = moss;
        let moss = content.block(moss);
        assert_eq!((moss.light_emission, moss.hardness), (7, Some(300)));
        assert_eq!(moss.look.faces, ["GlowMoss"; 6].map(String::from));
        // each has its item, numbered after those of the engine, which places it
        let items = ItemId::ENGINE.len();
        let names = beyond_engine(&game.item_names, items, &["amber", "glow_moss"]);
        let moss_index = items + names.iter().position(|n| n == "glow_moss").unwrap();
        let moss_item = ItemId::from_index(moss_index as u16);
        assert_eq!(content.items.len(), game.items.len() + 2);
        assert_eq!(content.item_names[items..], names[..]);
        assert_eq!(content.item_idents[moss_index], "GlowMoss");
        assert_eq!(content.item_named("glow_moss"), Some(moss_item));
        assert_eq!(moss.drops, vec![(1, moss_item, 1)], "it drops its item");
        let item = content.item(moss_item);
        assert_eq!(item.default_type, ItemType::Block(moss_block));
        assert_eq!((item.max_stack, item.category), (64, ItemCategory::Blocks));
        assert!(!content.same_properties(&Content::load(&game_folder()).unwrap()));
        assert!(!content.draws_like(&Content::load(&game_folder()).unwrap()));
    }

    #[test]
    fn a_block_declares_its_ambience() {
        let folder = game_folder_with(
            r#"(blocks: {
                "falls": (look: Transparent, ambience: "waterfall"),
                "spray": (like: "falls"),
                "pool": (like: "falls", ambience: "abyss/pool"),
            })"#,
        );
        let content = Content::load(folder.path()).unwrap();
        let ambience = |name: &str| {
            let block = content.block_named(name).unwrap();
            content.block(block).ambience.clone()
        };
        assert_eq!(ambience("falls").as_deref(), Some("waterfall"));
        // `like` takes it, and a block may give its own
        assert_eq!(ambience("spray").as_deref(), Some("waterfall"));
        assert_eq!(ambience("pool").as_deref(), Some("abyss/pool"));
        // a block without it has none
        assert_eq!(content.block(BlockId::Stone).ambience, None);
        // the chunks are heard otherwise: they are meshed again
        let game = Content::load(&game_folder()).unwrap();
        let mut heard = game.clone();
        heard.blocks[BlockId::Stone.index()].ambience = Some("waterfall".to_string());
        assert!(!heard.draws_like(&game));
    }

    #[test]
    fn an_item_only_the_files_define_is_numbered_after_the_items_of_the_blocks_by_name() {
        let folder = game_folder_with(
            r#"(
                blocks: {"glow_moss": (light: 7, drops: [(1, "moss_spore", 2)])},
                items: {
                    "moss_spore": (stack: 16, category: Nature, places: "glow_moss"),
                    "glow_moss": (category: Nature),
                },
            )"#,
        );
        let content = Content::load(folder.path()).unwrap();
        let game = Content::load(&game_folder()).unwrap();
        let items = ItemId::ENGINE.len();
        let names = beyond_engine(&game.item_names, items, &["glow_moss", "moss_spore"]);
        let [moss, spore] = ["glow_moss", "moss_spore"].map(|name| {
            ItemId::from_index((items + names.iter().position(|n| n == name).unwrap()) as u16)
        });
        assert_eq!(content.item_names[items..], names[..]);
        // the entry of the item of a block changes it
        assert_eq!(content.item(moss).category, ItemCategory::Nature);
        let spore_id = spore;
        let spore = content.item(spore);
        assert_eq!(
            (spore.max_stack, spore.category),
            (16, ItemCategory::Nature)
        );
        let block = content.block_named("glow_moss").unwrap();
        assert_eq!(spore.default_type, ItemType::Block(block));
        assert_eq!(content.block(block).drops, vec![(1, spore_id, 2)]);
        // an engine block has no item but the engine's
        assert_eq!(content.item_named("water"), None);
        let error = load(&[("bad.ron", r#"(items: {"Spore": ()})"#)]).unwrap_err();
        assert!(
            error
                .reason
                .contains("item \"Spore\": a name is words in lowercase"),
            "{error}"
        );
    }

    #[test]
    fn a_reload_keeps_the_numbers_of_the_items_and_holds_the_place_of_a_removed_one() {
        let before = Content::load(
            game_folder_with(r#"(blocks: {"amber": ()}, items: {"ruby": (stack: 8)})"#).path(),
        )
        .unwrap();
        let after = Content::reload(
            game_folder_with(r#"(items: {"opal": (), "ruby": (stack: 4)})"#).path(),
            &before,
        )
        .unwrap();
        let items = ItemId::ENGINE.len();
        // the items kept their numbers, the new one comes last
        let mut names = before.item_names[items..].to_vec();
        names.push("opal".to_string());
        assert_eq!(after.item_names[items..], names[..]);
        let index = |name: &str| after.item_names.iter().position(|n| n == name).unwrap();
        assert_eq!(index("opal"), after.item_names.len() - 1);
        assert_eq!(
            after.items[index("amber")],
            ItemProps::PLACEHOLDER,
            "the block is gone"
        );
        assert_eq!(after.items[index("ruby")].max_stack, 4);
        assert_eq!(after.items[index("opal")].default_type, ItemType::Generic);
        assert_eq!(after.flaw(), None);
    }

    #[test]
    fn a_reload_keeps_the_numbers_and_holds_the_place_of_a_removed_block() {
        let before = Content::load(
            game_folder_with(r#"(blocks: {"glow_moss": (light: 7), "amber": ()})"#).path(),
        )
        .unwrap();
        let after = Content::reload(
            game_folder_with(r#"(blocks: {"zinc": (hardness: 5.0), "glow_moss": (light: 3)})"#)
                .path(),
            &before,
        )
        .unwrap();
        let engine = BlockId::ENGINE.len();
        let game = Content::load(&game_folder()).unwrap();
        let mut names = beyond_engine(&game.block_names, engine, &["amber", "glow_moss"]);
        names.push("zinc".to_string());
        assert_eq!(after.block_names[engine..], names[..]);
        let index = |name: &str| after.block_names.iter().position(|n| n == name).unwrap();
        assert_eq!(after.blocks[index("glow_moss")].light_emission, 3);
        assert_eq!(after.blocks[index("zinc")].hardness, Some(500));
        let debug = after.block(BlockId::Debug);
        let amber = index("amber");
        assert_eq!(after.blocks[amber], BlockProps::placeholder(debug));
        assert_eq!(after.blocks[amber].look, debug.look);
        assert_eq!(after.blocks[amber].drops, vec![]);
        // the same files numbered afresh
        let fresh = Content::load(
            game_folder_with(r#"(blocks: {"zinc": (hardness: 5.0), "glow_moss": (light: 3)})"#)
                .path(),
        )
        .unwrap();
        assert_eq!(
            fresh.block_names[engine..],
            beyond_engine(&game.block_names, engine, &["glow_moss", "zinc"])[..]
        );
    }

    #[test]
    fn the_engine_blocks_cannot_leave_the_files() {
        let folder = edited_game_folder(&[]);
        let blocks = folder.path().join("blocks.ron");
        let text = std::fs::read_to_string(&blocks).unwrap();
        let without_debug: String = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("\"debug\":"))
            .map(|line| format!("{line}\n"))
            .collect();
        std::fs::write(&blocks, without_debug).unwrap();
        let game = Content::load(&game_folder()).unwrap();
        let error = Content::reload(folder.path(), &game).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("block \"debug\" is defined in no file"),
            "{error}"
        );
    }

    #[test]
    fn the_top_of_a_door_and_what_stands_open_have_no_item_of_their_own() {
        let content = Content::load(&game_folder()).unwrap();
        for (name, block) in content.block_names.iter().zip(&content.blocks) {
            let Some(palette) = block.palette else {
                continue;
            };
            let state = matches!(
                palette.form,
                Form::Door { top: true, .. }
                    | Form::Door { open: true, .. }
                    | Form::Trapdoor { open: true }
                    | Form::FenceGate { open: true }
            );
            assert_eq!(content.item_named(name).is_none(), state, "{name}");
        }
    }

    #[test]
    fn a_new_block_is_told_and_one_named_close_to_another_may_be_a_typo() {
        let folder = game_folder_with(
            r#"(blocks: {"tourch": (light: 9), "glow_moss": ()}, items: {"stik": (stack: 2)})"#,
        );
        let (content, new, _) = Content::load_telling(folder.path(), None).unwrap();
        // the blocks and items the game's own files add are told too: only those of extra.ron
        let told: Vec<String> = new
            .iter()
            .map(ToString::to_string)
            .filter(|line| line.contains("extra.ron"))
            .collect();
        assert_eq!(
            told,
            [
                "block \"glow_moss\" in extra.ron is new",
                "block \"tourch\" in extra.ron is new; did you mean \"torch\"?",
                "item \"stik\" in extra.ron is new; did you mean \"stick\"?",
            ],
            "the items of the new blocks are not told apart"
        );
        assert_eq!(
            content.item(ItemId::Stick).max_stack,
            64,
            "the stick is untouched"
        );
        assert_eq!(
            content.block(BlockId::Torch).light_emission,
            14,
            "the torch is untouched"
        );
        // a reload tells only the blocks it numbers anew
        let (_, again, _) = Content::load_telling(folder.path(), Some(&content)).unwrap();
        assert_eq!(again, []);
        assert_eq!(edit_distance("tourch", "torch"), 1);
        assert_eq!(edit_distance("stone", "tones"), 2);
        assert_eq!(edit_distance("", "ab"), 2);
    }

    #[test]
    fn a_syntax_error_names_the_file() {
        let error = load(&[("broken.ron", "(blocks: {\"torch\": (light: 9}")]).unwrap_err();
        assert_eq!(error.file.file_name().unwrap(), "broken.ron");
    }

    #[test]
    fn a_block_defined_in_two_files_names_both() {
        let error = load(&[
            ("a.ron", r#"(blocks: {"torch": (light: 9)})"#),
            ("b.ron", r#"(blocks: {"torch": (light: 8)})"#),
        ])
        .unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains("b.ron") && message.contains("a.ron"),
            "{message}"
        );
        assert!(message.contains("\"torch\""), "{message}");
    }

    #[test]
    fn the_content_goes_over_the_wire_unchanged() {
        let content = Content::load(&game_folder()).unwrap();
        let payload = crate::game_message_to_payload(&content);
        assert_eq!(
            crate::payload_to_game_message::<Content>(&payload).unwrap(),
            content
        );
    }

    #[test]
    fn a_namespace_is_split_off_and_the_base_one_is_dropped() {
        assert_eq!(split_namespace("dirt"), ("rustcraft", "dirt"));
        assert_eq!(split_namespace("abyss:glowcap"), ("abyss", "glowcap"));
        assert_eq!(split_namespace("rustcraft:dirt"), ("rustcraft", "dirt"));
        assert_eq!(canonical_name("rustcraft:dirt"), "dirt");
        assert_eq!(canonical_name("dirt"), "dirt");
        assert_eq!(canonical_name("abyss:glowcap"), "abyss:glowcap");
        assert_eq!(canonical_name("rustcrafty:dirt"), "rustcrafty:dirt");
    }

    #[test]
    fn a_content_name_is_bare_or_in_one_namespace() {
        for name in ["oak_log", "abyss:glowcap", "my_mod:iron_gear", "a1:b2"] {
            assert!(is_content_name(name), "{name}");
        }
        for name in [
            ":foo", "foo:", "a:b:c", "Foo:bar", "a :b", "foo:Bar", ":", "1a:b",
        ] {
            assert!(!is_content_name(name), "{name}");
        }
    }

    #[test]
    fn a_pack_names_its_blocks_items_and_mobs_in_its_namespace() {
        let file = r#"(
            blocks: {"abyss:glowcap": (like: "stone")},
            items: {"my_mod:iron_gear": (stack: 16)},
            mobs: {"abyss:glow_moth": (
                health: 4, size: (0.6, 0.4, 0.6), walk_speed: 1.6,
                model: "models/animated/Fox.glb", clips: [Idle, Walk], sounds: "fox",
            )},
        )"#;
        let (_content, base) = content_with_packs(&[("abyss", "glow.ron", file)]);
        let (content, ..) = Content::load_packs(&base, None).unwrap();
        assert!(content.block_named("abyss:glowcap").is_some());
        assert!(content.item_named("abyss:glowcap").is_some());
        assert!(content.item_named("my_mod:iron_gear").is_some());
        assert!(content.mob_named("abyss:glow_moth").is_some());
        // a reference in the base game's namespace names the bare name
        let names = Names::new(&content.block_names, &content.item_names);
        assert_eq!(
            names.block("like", "rustcraft:stone"),
            names.block("like", "stone")
        );
        assert!(names.block("like", "rustcraft:stone").is_ok());
    }

    #[test]
    fn a_malformed_namespaced_name_is_refused_with_a_clear_error() {
        for name in [":foo", "foo:", "a:b:c", "Foo:bar", "a :b"] {
            let file = format!(r#"(blocks: {{"{name}": ()}})"#);
            let error = load(&[("bad.ron", &file)]).unwrap_err();
            assert_eq!(error.file.file_name().unwrap(), "bad.ron");
            assert!(
                error
                    .reason
                    .contains(&format!("block \"{name}\": a name is words"))
                    && error.reason.contains("abyss:glowcap"),
                "{error}"
            );
        }
        let error = load(&[("bad.ron", r#"(items: {"rustcraft:ruby": ()})"#)]).unwrap_err();
        assert!(
            error
                .reason
                .contains("item \"rustcraft:ruby\": a name of the base game is written bare"),
            "{error}"
        );
    }
}
