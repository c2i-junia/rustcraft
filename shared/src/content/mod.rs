//! The properties of the blocks and the items, held in one table that every reader shares: the
//! getters of `BlockId` and `ItemId` read it, on any thread, with nothing passed to them. The
//! table is read from the content files (`files`), `assets/content/rustcraft/*.ron`.
//!
//! The table of the process is a snapshot that is never changed in place: `install` puts a new
//! one in its stead, and the old one is leaked, so that a reference taken from `content()` stays
//! valid for the whole process. A reader that reads several properties in a loop takes
//! `content()` once, so that it never reads some from one install and some from the next.

mod biomes;
mod blocks;
pub mod experiences;
mod families;
mod files;
mod items;
mod look;
pub mod manifest;
mod mobs;
mod recipes;
mod trees;

pub(crate) use blocks::tool_bit;
pub use blocks::BlockProps;
pub use experiences::{builtin_experiences, load_experiences, ExperiencePreset};
pub use families::Replaced;
pub(crate) use files::present;
pub use files::{canonical_name, split_namespace, ContentError, NewName, BASE_NAMESPACE};
pub use items::{DisplayName, ItemProps};
pub use look::{Behaviour, BlockFlags, Look, Shape, Sway, Tint};
pub use manifest::{
    discover_pack_manifests, resolve_pack_order, DiscoveredPack, LocalizedText, ModuleDef,
    PackAssetsDef, PackCategory, PackDep, PackIssue, PackManifest, SettingDef, SettingKind,
};
pub use mobs::{mob_name, Body, GiantProps, MobClip, MobProps};
pub use recipes::{Crafting, Distilling, Recipe, Tag};

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::world::{BlockId, ItemId, MobKind};

/// The properties of every block and every item, by their number. The server sends it whole to
/// its clients (`ServerToClientMessage::Content`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Content {
    /// Which install of the process this is: 0 for the content the process starts with, one
    /// more at each `install`. What the caches built from the content watch.
    pub generation: u32,
    /// The name of each block, by `BlockId::index`, as the files and the commands name it:
    /// `oak_log`. What a world saves its blocks as (`docs/rfcs/content-registry.md`, 3).
    pub block_names: Vec<String>,
    /// The Rust name of each block, by `BlockId::index`, which names its textures and which RON
    /// writes it as: `OakLog`.
    pub block_idents: Vec<String>,
    /// By `BlockId::index`: the blocks of `BlockId::ENGINE` first, in their order.
    pub blocks: Vec<BlockProps>,
    /// The name of each item, by `ItemId::index`, as the files and the commands name it:
    /// `oak_log`. What a world saves its items as.
    pub item_names: Vec<String>,
    /// The Rust name of each item, by `ItemId::index`, which names its texture, its key in the
    /// language files and which RON writes it as: `OakLog`.
    pub item_idents: Vec<String>,
    /// By `ItemId::index`: the items of `ItemId::ENGINE` first, in their order.
    pub items: Vec<ItemProps>,
    /// By `ItemId::index`, the name each item the files name is shown under: its own, or that
    /// of its block (`ItemId::display_name`).
    pub item_display: std::collections::BTreeMap<u16, DisplayName>,
    /// The blocks by the other names the files give them (`aliases`), their former ones.
    pub block_aliases: std::collections::BTreeMap<String, BlockId>,
    /// The items by the other names the files give them, and the block of their name gives them.
    pub item_aliases: std::collections::BTreeMap<String, ItemId>,
    /// The recipes, what a furnace smelts and burns, and the families of items they take.
    pub crafting: Crafting,
    /// The name of each kind of mob, by `MobKind::index`, as the files and the commands name
    /// it: those of `MobKind::ALL` first, in its order, then those of the packs
    /// (`MobKind::Pack`). What a world saves its pack kinds as.
    pub mob_names: Vec<String>,
    /// By `MobKind::index`: the numbers of each kind of mob, as `mob_names`.
    pub mobs: Vec<MobProps>,
    /// By `BlockId::index`, the module of the base game (`rustcraft:magic`) or the pack
    /// (`abyss`) whose file defines each block (`PackManifest::origin_of_file`); empty for a
    /// placeholder. Read through `block_origin`.
    pub block_origins: Vec<String>,
    /// By `ItemId::index`, where each item comes from, as `block_origins`: the item of a block
    /// comes from the block's file.
    pub item_origins: Vec<String>,
    /// By `MobKind::index`, where each kind of mob comes from, as `block_origins`.
    pub mob_origins: Vec<String>,
    /// By the index of `crafting.recipes`, where each recipe comes from, as `block_origins`.
    pub recipe_origins: Vec<String>,
    /// The manifests of the packs read: the base game's first, then those of the packs beside
    /// it, in the order of their folders' names.
    pub pack_manifests: Vec<PackManifest>,
    /// The biomes of the Atlas set (`BiomeSet::Atlas`), by id: those of the base game in the
    /// order of its files, then those of the packs by key (`biomes`). What `Biomes::atlas`
    /// builds.
    pub biomes: Vec<crate::world::BiomeDef>,
    /// The shapes of trees of the content (`TreeShape`): those of the base game in the order of
    /// its files, then those of the packs by key (`trees`). The biomes carry those they grow.
    pub trees: Vec<crate::world::TreeShape>,
}

/// How many blocks, items, kinds of mobs and recipes a module or a pack brings
/// (`Content::module_content_counts`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModuleContentCounts {
    pub blocks: usize,
    pub items: usize,
    pub mobs: usize,
    pub recipes: usize,
}

impl Content {
    /// The module of the base game or the pack the block `id` comes from (`block_origins`);
    /// empty for a placeholder or a number the content does not define.
    pub fn block_origin(&self, id: BlockId) -> &str {
        origin_at(&self.block_origins, id.index())
    }

    /// Where the item `id` comes from, as `block_origin`.
    pub fn item_origin(&self, id: ItemId) -> &str {
        origin_at(&self.item_origins, id.index())
    }

    /// Where the kind of mob `kind` comes from, as `block_origin`.
    pub fn mob_origin(&self, kind: MobKind) -> &str {
        origin_at(&self.mob_origins, kind.index())
    }

    /// Where the recipe of index `index` of `crafting.recipes` comes from, as `block_origin`.
    pub fn recipe_origin(&self, index: usize) -> &str {
        origin_at(&self.recipe_origins, index)
    }

    /// How many blocks, items, kinds of mobs and recipes come from the module or the pack
    /// `module_id`.
    pub fn module_content_counts(&self, module_id: &str) -> ModuleContentCounts {
        let count = |origins: &[String]| origins.iter().filter(|o| *o == module_id).count();
        ModuleContentCounts {
            blocks: count(&self.block_origins),
            items: count(&self.item_origins),
            mobs: count(&self.mob_origins),
            recipes: count(&self.recipe_origins),
        }
    }

    /// The manifests of the packs read, the base game's first (`pack_manifests`).
    pub fn pack_manifests(&self) -> &[PackManifest] {
        &self.pack_manifests
    }

    /// The ids of the packs read, the base game's first (`pack_manifests`).
    pub fn pack_ids(&self) -> Vec<String> {
        self.pack_manifests
            .iter()
            .map(|pack| pack.id.clone())
            .collect()
    }

    /// The properties of the block `id`, those of `BlockId::Debug` for a number the content
    /// does not define, as one a server of other content may send.
    #[inline]
    pub fn block(&self, id: BlockId) -> &BlockProps {
        self.blocks
            .get(id.index())
            .unwrap_or(&self.blocks[BlockId::Debug.index()])
    }

    /// The block named `name`, as the files name it, or by one of its aliases.
    pub fn block_named(&self, name: &str) -> Option<BlockId> {
        self.block_names
            .iter()
            .position(|known| known == name)
            .map(|index| BlockId::from_index(index as u16))
            .or_else(|| self.block_aliases.get(name).copied())
    }

    /// What makes this content unfit to install, `None` when it is whole: a block or an item of
    /// the engine it lacks, a block or an item without its name or Rust name.
    /// What a client checks of the content a server sends (`engine_mismatch`).
    pub fn flaw(&self) -> Option<String> {
        if self.blocks.len() < BlockId::ENGINE.len() {
            return Some("not one entry per block of the engine".to_string());
        }
        if self.block_names.len() != self.blocks.len()
            || self.block_idents.len() != self.blocks.len()
        {
            return Some(format!(
                "not one name per block: {} blocks, {} names, {} Rust names",
                self.blocks.len(),
                self.block_names.len(),
                self.block_idents.len()
            ));
        }
        if self.items.len() < ItemId::ENGINE.len() {
            return Some("not one entry per item of the engine".to_string());
        }
        if self.mobs.len() < MobKind::ALL.len() || self.mob_names.len() != self.mobs.len() {
            return Some("not one entry per kind of mob".to_string());
        }
        (self.item_names.len() != self.items.len() || self.item_idents.len() != self.items.len())
            .then(|| {
                format!(
                    "not one name per item: {} items, {} names, {} Rust names",
                    self.items.len(),
                    self.item_names.len(),
                    self.item_idents.len()
                )
            })
    }

    /// Why a game cannot play with this content, a server's: it is not whole (`flaw`), or the
    /// blocks and the items its engine names (`BlockId::ENGINE`, `ItemId::ENGINE`) are not the
    /// first of the content, by the same names. `None` when it can, whatever the content holds
    /// after them.
    pub fn engine_mismatch(&self) -> Option<String> {
        if let Some(flaw) = self.flaw() {
            return Some(format!("The content of the server is broken: {flaw}"));
        }
        // whole: it names every block and every item of the engine
        let first_other = |kind: &str, ours: Vec<String>, theirs: &[String]| {
            let (number, (ours, theirs)) = ours
                .iter()
                .zip(theirs)
                .enumerate()
                .find(|(_, (ours, theirs))| ours != theirs)?;
            Some(format!(
                "The server and this game do not have the same {kind}s: {kind} {number} is \
                 \"{theirs}\" on the server and \"{ours}\" in this game"
            ))
        };
        let blocks = BlockId::ENGINE
            .into_iter()
            .map(files::engine_name)
            .collect();
        let items = ItemId::ENGINE
            .into_iter()
            .map(files::engine_item_name)
            .collect();
        first_other("block", blocks, &self.block_names)
            .or_else(|| first_other("item", items, &self.item_names))
    }

    /// Gives each of `names` the content does not define a block of its own, after the others:
    /// a placeholder (`BlockProps::placeholder`), as for a block a world holds that the
    /// content no longer has.
    pub fn hold_places(&mut self, names: impl IntoIterator<Item = String>) {
        let placeholder = BlockProps::placeholder(self.block(BlockId::Debug));
        for name in names {
            if self.block_named(&name).is_none() {
                self.block_origins.resize(self.blocks.len(), String::new());
                self.block_origins.push(String::new());
                self.block_idents.push(crate::utils::pascal_case(&name));
                self.block_names.push(name);
                self.blocks.push(placeholder.clone());
            }
        }
    }

    /// Gives each of `names` the content does not define an item of its own, after the others:
    /// a placeholder (`ItemProps::PLACEHOLDER`), as for an item a world holds that the content
    /// no longer has.
    pub fn hold_item_places(&mut self, names: impl IntoIterator<Item = String>) {
        for name in names {
            if self.item_named(&name).is_none() {
                self.item_origins.resize(self.items.len(), String::new());
                self.item_origins.push(String::new());
                self.item_idents.push(crate::utils::pascal_case(&name));
                self.item_names.push(name);
                self.items.push(ItemProps::PLACEHOLDER);
            }
        }
    }

    /// The properties of the item `id`, those of a placeholder for a number the content does
    /// not define, as one a server of other content may send.
    #[inline]
    pub fn item(&self, id: ItemId) -> &ItemProps {
        self.items
            .get(id.index())
            .unwrap_or(&ItemProps::PLACEHOLDER)
    }

    /// The numbers of the kind of mob `kind`, those of the first kind for a pack kind the
    /// content does not define, as one a server of other content may send.
    #[inline]
    pub fn mob(&self, kind: MobKind) -> &MobProps {
        self.mobs.get(kind.index()).unwrap_or(&self.mobs[0])
    }

    /// The kind of mob numbered `index` (`MobKind::index`), if the content has one.
    pub fn mob_kind(&self, index: usize) -> Option<MobKind> {
        if index >= self.mobs.len() {
            return None;
        }
        Some(
            MobKind::ALL
                .get(index)
                .copied()
                .unwrap_or_else(|| MobKind::Pack((index - MobKind::ALL.len()) as u16)),
        )
    }

    /// The kind of mob named `name`, as the files name it.
    pub fn mob_named(&self, name: &str) -> Option<MobKind> {
        let index = self.mob_names.iter().position(|known| known == name)?;
        self.mob_kind(index)
    }

    /// The item named `name`, as the files name it, or by one of its aliases.
    pub fn item_named(&self, name: &str) -> Option<ItemId> {
        self.item_names
            .iter()
            .position(|known| known == name)
            .map(|index| ItemId::from_index(index as u16))
            .or_else(|| self.item_aliases.get(name).copied())
    }
}

/// The origin of the entry `index` of `origins`, empty when it has none.
fn origin_at(origins: &[String], index: usize) -> &str {
    origins.get(index).map_or("", String::as_str)
}

/// The content of the process: null until it starts (`start`, or the first read), then always a
/// pointer leaked by `Box::leak` or `Box::into_raw`, never freed.
static CONTENT: AtomicPtr<Content> = AtomicPtr::new(ptr::null_mut());

/// Held by `install`, so that two installs at once still count their generations one by one.
static INSTALLING: Mutex<()> = Mutex::new(());

/// The folder of the content files of the base game in the assets folder `assets`.
pub fn folder(assets: &Path) -> PathBuf {
    assets.join("content").join("rustcraft")
}

/// The name and the folder of each pack beside `base`, the folder of the base game: every other
/// folder of the folder that holds it (`content/`), in the order of their names.
pub fn pack_folders(base: &Path) -> Vec<(String, PathBuf)> {
    let Some(Ok(entries)) = base.parent().map(crate::web_files::read_dir) else {
        return Vec::new();
    };
    let mut packs: Vec<(String, PathBuf)> = entries
        .into_iter()
        .filter(|path| crate::web_files::is_dir(path) && path.file_name() != base.file_name())
        .filter_map(|path| Some((path.file_name()?.to_str()?.to_string(), path)))
        .collect();
    packs.sort();
    packs
}

/// The content files of the source tree: those a process reads that was not started on others,
/// such as the tests.
fn source_folder() -> PathBuf {
    folder(&crate::paths::source_assets())
}

/// The content of the process: the content it started with until an `install`. On x86-64 a
/// read is a plain load of the pointer, then of the entry.
#[inline]
pub fn content() -> &'static Content {
    let current = CONTENT.load(Ordering::Acquire);
    if current.is_null() {
        return start_from_source();
    }
    // SAFETY: `CONTENT` only ever holds null or a leaked pointer, which nothing frees.
    unsafe { &*current }
}

/// Starts the process on the content files of the source tree, on its first read, as a process
/// that `start` was not called in.
///
/// # Panics
///
/// If they cannot be read: nothing can go on without content.
#[cold]
#[inline(never)]
fn start_from_source() -> &'static Content {
    let folder = source_folder();
    let loaded = Content::load_packs(&folder, None).map(|(content, ..)| content);
    let loaded = loaded.unwrap_or_else(|err| {
        panic!("the game has no content: {err} (start it with --assets-folder-path)")
    });
    start_with(loaded)
}

/// Makes `start` the content the process starts with, unless another thread started it in the
/// meantime. Returns the content of the process.
fn start_with(start: Content) -> &'static Content {
    let start = Box::into_raw(Box::new(start));
    match CONTENT.compare_exchange(ptr::null_mut(), start, Ordering::AcqRel, Ordering::Acquire) {
        // SAFETY: `start` comes from `Box::into_raw`, and is now never freed.
        Ok(_) => unsafe { &*start },
        Err(current) => {
            // SAFETY: `start` was never shared: it is freed once, here.
            drop(unsafe { Box::from_raw(start) });
            // SAFETY: as in `content`.
            unsafe { &*current }
        }
    }
}

/// The folder of content files a game whose assets hold `folder` reads: `folder`, or the
/// source tree's if it does not exist, as under `cargo run` without the assets of a release.
/// `None` if neither exists.
pub fn files_folder(folder: &Path) -> Option<PathBuf> {
    [folder.to_path_buf(), source_folder()]
        .into_iter()
        .find(|folder| crate::web_files::is_dir(folder))
}

/// Starts the process on the content files of `files_folder(folder)` and of the packs beside it
/// (`Content::load_packs`), what a game does before anything reads its content, and returns that
/// folder. If the process already has content, the content of the files is installed over it,
/// numbered as it, unless it is the same.
pub fn start(folder: &Path) -> Result<PathBuf, ContentError> {
    let folder = files_folder(folder).ok_or_else(|| ContentError {
        file: folder.to_path_buf(),
        reason: "no such folder of content files".to_string(),
    })?;
    let started = !CONTENT.load(Ordering::Acquire).is_null();
    let (loaded, new, replaced) = Content::load_packs(&folder, started.then(content))?;
    tell_new_names(&new);
    tell_replaced(&replaced);
    if !started {
        start_with(loaded);
    } else if !loaded.same_properties(content()) {
        install(loaded);
    }
    Ok(folder)
}

/// Reads the content files of `folder` alone as a game would, without installing them, for the
/// `--check-content DIR` flag of the server: what an agent runs after editing them instead of
/// building and starting a game.
///
/// Returns the lines to tell on success: the warnings (a block or an item that is new and
/// close to the name of another, so may be a typo), then the notes (the other new names, the
/// members of a family that a file writes out instead), which are only counted unless
/// `verbose`, then a summary. Fails with the first error, which names the file, the block,
/// item, recipe or mob, and what is wrong with it.
pub fn check(folder: &Path, verbose: bool) -> Result<Vec<String>, ContentError> {
    told_check(folder, Content::load_telling(folder, None)?, verbose)
}

/// `check` over the files of `base` and of the packs beside it (`Content::load_packs`), as a
/// game reads them: `--check-content` without a folder.
pub fn check_packs(base: &Path, verbose: bool) -> Result<Vec<String>, ContentError> {
    told_check(base, Content::load_packs(base, None)?, verbose)
}

/// The lines `check` tells of `loaded`, the content read from `folder`, of its new names `new`
/// and of the members of a family `replaced` written out.
fn told_check(
    folder: &Path,
    (loaded, new, replaced): (Content, Vec<NewName>, Vec<Replaced>),
    verbose: bool,
) -> Result<Vec<String>, ContentError> {
    if let Some(flaw) = loaded.flaw() {
        return Err(ContentError {
            file: folder.to_path_buf(),
            reason: flaw,
        });
    }
    let mut lines: Vec<String> = new
        .iter()
        .filter(|name| name.near.is_some())
        .map(|name| format!("warning: {name}"))
        .collect();
    let notes: Vec<String> = new
        .iter()
        .filter(|name| name.near.is_none())
        .map(ToString::to_string)
        .chain(replaced.iter().map(ToString::to_string))
        .collect();
    if verbose {
        lines.extend(notes.iter().map(|note| format!("note: {note}")));
    } else if !notes.is_empty() {
        lines.push(format!(
            "{} notes (new names, family members a file writes out); --verbose lists them",
            notes.len()
        ));
    }
    lines.push(format!(
        "content of {} is valid: {} blocks, {} items, {} recipes, {} smelting, {} fuels, {} mobs, \
         {} biomes, {} trees",
        folder.display(),
        loaded.blocks.len(),
        loaded.items.len(),
        loaded.crafting.recipes.len(),
        loaded.crafting.smelting.len(),
        loaded.crafting.fuels.len(),
        loaded.mobs.len(),
        loaded.biomes.len(),
        loaded.trees.len(),
    ));
    Ok(lines)
}

/// Logs each of `new`: a warning for one that may be a typo.
pub fn tell_new_names(new: &[NewName]) {
    for block in new {
        if block.near.is_some() {
            bevy_log::warn!("{block}");
        } else {
            bevy_log::info!("{block}");
        }
    }
}

/// Logs each of `replaced`, as the family's definition a file's own replaces is silent.
pub fn tell_replaced(replaced: &[Replaced]) {
    for member in replaced {
        bevy_log::info!("{member}");
    }
}

/// Makes `new` the content of the process, as the generation after the current one, and
/// returns it. The previous content is leaked: the references to it stay valid.
///
/// # Panics
///
/// If `new` is not whole (`Content::flaw`), which every read would trip on.
pub fn install(new: Content) -> &'static Content {
    if let Some(flaw) = new.flaw() {
        panic!("{flaw}");
    }
    let _installing = INSTALLING.lock().unwrap_or_else(PoisonError::into_inner);
    store(new)
}

/// Makes the content of the process as `change` changes it the content of the process, as
/// `install` does: it is cloned and installed under one lock, so that an install in between is
/// not lost.
///
/// # Panics
///
/// If the changed content is not whole (`Content::flaw`).
pub fn install_changed(change: impl FnOnce(&mut Content)) -> &'static Content {
    let _installing = INSTALLING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut new = content().clone();
    change(&mut new);
    if let Some(flaw) = new.flaw() {
        panic!("{flaw}");
    }
    store(new)
}

/// Makes `new` the content of the process, as `install` does, under its lock.
fn store(mut new: Content) -> &'static Content {
    new.generation = content().generation + 1;
    let new = Box::leak(Box::new(new));
    CONTENT.store(new, Ordering::Release);
    new
}

/// The ids of the packs the content of the process was read from, the base game's first.
pub fn active_pack_ids() -> Vec<String> {
    content().pack_ids()
}

/// Which content a session's caches were last built for: its generation and the packs it was
/// read from. Cheap to compare, unlike two `Content`s, and owned, unlike `content()`.
#[derive(bevy_ecs::resource::Resource, Debug, Clone, PartialEq, Eq)]
pub struct SessionContent {
    /// `Content::generation`.
    pub generation: u32,
    /// `Content::pack_ids`: the base game's first.
    pub packs: Vec<String>,
}

impl SessionContent {
    /// That of `content`.
    pub fn of(content: &Content) -> Self {
        Self {
            generation: content.generation,
            packs: content.pack_ids(),
        }
    }

    /// That of the content of the process.
    pub fn current() -> Self {
        Self::of(content())
    }

    /// Whether `content` is the install this was taken from.
    pub fn matches(&self, content: &Content) -> bool {
        self.generation == content.generation
    }

    /// Whether `content` was read from the same packs, in the same order.
    pub fn same_packs(&self, content: &Content) -> bool {
        self.packs
            .iter()
            .map(String::as_str)
            .eq(content.pack_manifests.iter().map(|pack| pack.id.as_str()))
    }
}

thread_local! {
    /// Whether a name the content lacks, read on this thread, is given a placeholder
    /// (`HoldingPlaces`).
    static HOLDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While it lives, a block or an item that a file read on this thread names but the content
/// lacks is given a placeholder (`hold_block_place`): what the server reads the files of a world
/// under, `world.ron` and the files of its players, which may hold content that is gone.
/// Elsewhere such a name is an error, as in a file of the client.
pub struct HoldingPlaces(bool);

impl HoldingPlaces {
    pub fn begin() -> Self {
        Self(HOLDING.replace(true))
    }
}

impl Drop for HoldingPlaces {
    fn drop(&mut self) {
        HOLDING.set(self.0);
    }
}

/// The block a file reads by the Rust name `ident` that the content of the process does not
/// define, as a world or a player file holds one of content that is gone, while this thread is
/// `HoldingPlaces`: a placeholder is installed in its place (`Content::hold_places`), so that
/// the file reads and the block is saved back under its name. `None` when `ident` cannot name a
/// block, or when the thread holds no places.
pub fn hold_block_place(ident: &str) -> Option<BlockId> {
    hold_place("block", ident, Content::block_named, |content, name| {
        content.hold_places([name]);
    })
}

/// The item a file reads by the Rust name `ident` that the content of the process does not
/// define, given a placeholder as `hold_block_place` gives a block one.
pub fn hold_item_place(ident: &str) -> Option<ItemId> {
    hold_place("item", ident, Content::item_named, |content, name| {
        content.hold_item_places([name]);
    })
}

/// `hold_block_place` or `hold_item_place`: the `kind` of `ident` that `find` finds in the
/// content, once `hold` gave it a place if it had none.
fn hold_place<Id>(
    kind: &str,
    ident: &str,
    find: impl Fn(&Content, &str) -> Option<Id>,
    hold: impl Fn(&mut Content, String),
) -> Option<Id> {
    let name = crate::utils::snake_case(ident);
    if !HOLDING.get() || !files::is_content_name(&name) || crate::utils::pascal_case(&name) != ident
    {
        return None;
    }
    let _installing = INSTALLING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(id) = find(content(), &name) {
        return Some(id);
    }
    bevy_log::warn!("The content defines no {kind} named {name}: it is kept as a placeholder");
    let mut held = content().clone();
    hold(&mut held, name.clone());
    find(store(held), &name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checking_the_source_folder_passes_and_tells_a_possible_typo() {
        let lines = check(&source_folder(), false).unwrap();
        assert!(lines.last().unwrap().contains("is valid"), "{lines:?}");
        let folder = files::tests::game_folder_with(r#"(blocks: {"tourch": (light: 9)})"#);
        let lines = check(folder.path(), false).unwrap();
        assert!(
            lines.iter().any(
                |line| line.starts_with("warning: ") && line.contains("did you mean \"torch\"")
            ),
            "{lines:?}"
        );
    }

    /// The examples of `docs/reference/content-format.md`: each ```ron block is added to a copy
    /// of the game's files and loaded; a ```ron schema-only one (a mob of the engine, which a
    /// file cannot add) is parsed.
    #[test]
    fn docs_examples_validate() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/reference/content-format.md");
        let text = std::fs::read_to_string(path).unwrap();
        let mut examples = Vec::new();
        let mut open: Option<(String, String)> = None;
        for line in text.lines() {
            match (&mut open, line.strip_prefix("```")) {
                (None, Some(info)) if info.starts_with("ron") || info == "toml pack" => {
                    open = Some((info.to_string(), String::new()))
                }
                (Some(_), Some("")) => examples.extend(open.take()),
                (Some((_, body)), _) => {
                    body.push_str(line);
                    body.push('\n');
                }
                _ => {}
            }
        }
        assert!(examples.len() >= 8, "found {} examples", examples.len());
        for (info, body) in examples {
            if info == "toml pack" {
                manifest::PackManifest::parse(&body).unwrap_or_else(|err| panic!("{err}\n{body}"));
            } else if info == "ron schema-only" {
                ron::de::from_str::<files::ContentFile>(&body)
                    .unwrap_or_else(|err| panic!("{err}\n{body}"));
            } else {
                let folder = files::tests::game_folder_with(&body);
                check(folder.path(), false).unwrap_or_else(|err| panic!("{err}\n{body}"));
            }
        }
    }

    #[test]
    fn checking_counts_the_notes_unless_verbose() {
        let short = check(&source_folder(), false).unwrap();
        // the warnings, then one line for the notes, then the summary
        assert!(
            !short.iter().any(|line| line.starts_with("note: ")),
            "{short:?}"
        );
        assert_eq!(
            short
                .iter()
                .filter(|line| line.contains(" notes ("))
                .count(),
            1,
            "{short:?}"
        );
        let long = check(&source_folder(), true).unwrap();
        assert!(long.len() > short.len(), "{long:?}");
        assert!(long.iter().any(|line| line.starts_with("note: ")));
        assert!(!long.iter().any(|line| line.contains(" notes (")));
    }

    #[test]
    fn checking_a_partial_folder_is_named_after_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("a.ron"), "(blocks: {})").unwrap();
        let error = check(folder.path(), false).unwrap_err();
        assert_eq!(error.file, folder.path());
    }

    #[test]
    fn checking_a_broken_file_names_the_file_and_the_key() {
        let folder = files::tests::game_folder_with(r#"(blocks: {"amber": (light: 99)})"#);
        let error = check(folder.path(), false).unwrap_err().to_string();
        assert!(error.contains("extra.ron"), "{error}");
        assert!(error.contains("amber"), "{error}");
        let folder = files::tests::game_folder_with(r#"(blocks: {"amber": (lite: 9)})"#);
        let error = check(folder.path(), false).unwrap_err().to_string();
        assert!(
            error.contains("extra.ron") && error.contains("lite"),
            "{error}"
        );
    }

    #[test]
    fn the_content_has_one_entry_per_block_and_per_item() {
        let loaded = Content::load(&source_folder()).unwrap();
        assert_eq!(loaded.generation, 0);
        // the engine's, then those the files add (the workstations of the villages, the eggs)
        assert!(loaded.blocks.len() >= BlockId::ENGINE.len());
        assert_eq!(loaded.blocks.len(), loaded.block_names.len());
        assert!(loaded.items.len() >= ItemId::ENGINE.len());
        assert_eq!(loaded.items.len(), loaded.item_names.len());
    }

    #[test]
    fn the_process_starts_on_the_content_files_of_the_source_tree() {
        let (packs, ..) = Content::load_packs(&source_folder(), None).unwrap();
        assert!(content().same_properties(&packs));
        // started already: the same files change nothing
        let started = content();
        assert_eq!(start(&source_folder()), Ok(source_folder()));
        assert!(content().same_properties(started));
        assert_eq!(
            start(Path::new("/no/such/folder")),
            Ok(source_folder()),
            "the source tree's instead"
        );
    }

    /// The only test that installs: it installs content equal to that of the process, so that
    /// the tests running beside it read the same properties before and after.
    #[test]
    fn an_install_is_the_next_generation_and_what_the_getters_read() {
        let before = content();
        let installed = install(content().clone());
        assert!(installed.generation > before.generation);
        assert!(content().generation >= installed.generation);
        assert_eq!(content().blocks, before.blocks);
        assert_eq!(content().items, before.items);
        // the old snapshot is still readable
        assert_eq!(before.block(BlockId::Torch).light_emission, 14);
    }

    /// A world with the Abyss on, then one with it off: the second reads none of its blocks,
    /// items, mobs or manifest, and its session is told apart by its packs.
    #[test]
    fn the_packs_a_world_enables_toggle_their_content() {
        let base = source_folder();
        let abyss: &[String] = &["abyss".to_string()];
        let none: &[String] = &[];
        let with = Content::load_packs_filtered(&base, Some(abyss)).unwrap();
        let without = Content::load_packs_filtered(&base, Some(none)).unwrap();

        let brought = with.module_content_counts("abyss");
        assert!(brought.blocks > 0 && brought.items > 0 && brought.mobs > 0);
        assert_eq!(
            without.module_content_counts("abyss"),
            ModuleContentCounts::default()
        );
        assert_eq!(with.pack_ids(), ["rustcraft", "abyss"]);
        assert_eq!(without.pack_ids(), ["rustcraft"]);
        assert_eq!(with.blocks.len(), without.blocks.len() + brought.blocks);
        assert_eq!(with.mobs.len(), without.mobs.len() + brought.mobs);

        let session = SessionContent::of(&with);
        assert!(session.same_packs(&with));
        assert!(!session.same_packs(&without));
        assert!(SessionContent::of(&without).same_packs(&without));
        // both loaded, never installed: the same generation
        assert!(session.matches(&without));
        assert!(!with.same_properties(&without));
        assert!(!with.draws_like(&without));
    }

    #[test]
    #[should_panic(expected = "not one name per block")]
    fn an_install_of_a_table_without_a_name_per_block_fails() {
        let mut nameless = content().clone();
        nameless.block_idents.pop();
        install(nameless);
    }

    #[test]
    fn a_game_plays_with_content_whose_engine_blocks_are_its_own() {
        let mut server = content().clone();
        server.hold_places(["glow_moss".to_string()]);
        assert_eq!(server.engine_mismatch(), None, "blocks after the engine's");

        let mut renamed = content().clone();
        renamed.block_names[3] = "granite".to_string();
        let reason = renamed.engine_mismatch().unwrap();
        assert!(
            reason.contains("block 3 is \"granite\" on the server and \"stone\" in this game"),
            "{reason}"
        );

        let mut older = content().clone();
        older.block_names.truncate(10);
        older.block_idents.truncate(10);
        older.blocks.truncate(10);
        let reason = older.engine_mismatch().unwrap();
        assert!(
            reason.contains("not one entry per block of the engine"),
            "{reason}"
        );

        let mut broken = content().clone();
        broken.block_names.push("extra".to_string());
        let reason = broken.engine_mismatch().unwrap();
        assert!(reason.contains("not one name per block"), "{reason}");

        let mut renamed = content().clone();
        renamed.item_names[18] = "twig".to_string();
        let reason = renamed.engine_mismatch().unwrap();
        assert!(
            reason.contains("item 18 is \"twig\" on the server and \"stick\" in this game"),
            "{reason}"
        );
        let mut broken = content().clone();
        broken.item_idents.pop();
        let reason = broken.engine_mismatch().unwrap();
        assert!(reason.contains("not one name per item"), "{reason}");
    }

    /// What the files of a world read by a Rust name: a known one installs nothing, and a word
    /// no block or item could be named is not given a place. A placeholder installed is the
    /// test `server/tests/removed_pack.rs`, in a process of its own.
    #[test]
    fn a_name_read_from_a_file_is_given_a_place_only_if_it_could_name_one() {
        let before = content();
        assert_eq!(
            hold_item_place("NotAnItem"),
            None,
            "not while reading a world"
        );
        let _holding = HoldingPlaces::begin();
        assert_eq!(hold_item_place("Stick"), Some(ItemId::Stick));
        assert_eq!(hold_block_place("Stone"), Some(BlockId::Stone));
        for ident in ["glow_moss", "Glow_Moss", "", "glowMoss"] {
            assert_eq!(hold_item_place(ident), None, "{ident}");
            assert_eq!(hold_block_place(ident), None, "{ident}");
        }
        // no placeholder was installed. Not `ptr::eq(content(), before)`: the test of
        // `install`, beside this one, installs content equal to the process's
        assert_eq!(content().block_names, before.block_names);
        assert_eq!(content().item_names, before.item_names);
    }

    #[test]
    fn an_item_a_world_holds_that_the_content_lacks_holds_its_place() {
        let mut held = content().clone();
        held.hold_item_places(["ruby".to_string(), "stick".to_string()]);
        let ruby = ItemId::from_index(content().items.len() as u16);
        assert_eq!(
            held.items.len(),
            content().items.len() + 1,
            "the stick is known"
        );
        assert_eq!(held.item_named("ruby"), Some(ruby));
        assert_eq!(held.item_idents[ruby.index()], "Ruby");
        assert_eq!(*held.item(ruby), ItemProps::PLACEHOLDER);
        // marked so, which no item of the files is (the item browser leaves it out)
        assert!(held.item(ruby).placeholder);
        assert!(held
            .items
            .iter()
            .take(content().items.len())
            .all(|item| !item.placeholder));
        assert_eq!(held.flaw(), None);
        // a number no content defines reads as a placeholder
        assert_eq!(
            *content().item(ItemId::from_index(u16::MAX)),
            ItemProps::PLACEHOLDER
        );
    }

    #[test]
    #[should_panic(expected = "not one entry per block of the engine")]
    fn an_install_of_a_table_of_the_wrong_size_fails() {
        let mut short = content().clone();
        short.blocks.truncate(BlockId::ENGINE.len() - 1);
        install(short);
    }
}
