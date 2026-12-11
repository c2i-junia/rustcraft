//! What a world's folder holds that both sides read: `world.ron` (`WorldMeta`), its format
//! version, and the atomic write every file of the folder goes through. The server loads and
//! saves worlds (`server/src/world/format.rs`); the client lists them, makes new ones and
//! repairs their `world.ron` (`client/src/ui/menus/worlds.rs`).

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::Path;

use bevy::math::IVec3;
use ron::ser::PrettyConfig;
use serde::{Deserialize, Serialize};

use crate::players::game_mode::GameMode;
use crate::world::hostiles::Difficulty;
use crate::world::power::PowerLine;
use crate::world::{
    DroppedItem, MobId, ServerMob, WeatherKind, WorldGenSettings, WorldSeed, Zipline,
};

/// Name of the file of a world that holds its metadata.
pub const WORLD_FILE: &str = "world.ron";

/// Version of the layout written by this code: `world.ron` is the metadata only and the chunks
/// are in the files of `chunks/`. The single-file formats that preceded it have no version.
/// Version 1 had the same layout, but its blocks had no level. Version 2 had no `containers/`:
/// it reads as a version 3 world without chests. Version 3 wrote the chunks cell by cell, where
/// version 4 writes the runs of equal cells: the reader of a chunk takes both. Version 4 wrote a
/// file per chunk, where version 5 writes a file per region of chunks: the chunks a region does
/// not hold are read from their own files.
///
/// Bump it when the files written to a world's folder change in a way an older reader would
/// misread (the layout, `WorldMeta`, the chunk encoding), and add a conversion from the
/// previous version on load. Version 6 lists the names of the blocks of the world in
/// `world.ron` (`WorldMeta::block_names`), by the numbers its chunk files hold them as: an older
/// game would misread a world holding blocks only the content files define. A world without
/// the list reads as one of `LEGACY_BLOCK_NAMES`. Version 7 lists the names of its items as
/// well (`WorldMeta::item_names`), by the numbers its chest and furnace files hold them as, for
/// the same reason; a world without that list reads as one of `LEGACY_ITEM_NAMES`. Adding a
/// block or an item needs no bump. Version 8 lists the names of the kinds of mobs the packs
/// define (`WorldMeta::mob_names`), by the numbers its mobs hold them as (`MobKind::Pack`): a
/// load maps them to those of the process, and parks a mob of a kind no pack defines any more
/// (`WorldMeta::orphaned_mobs`, which needs no bump: an older reader ignores it). A world without the list reads as one without pack mobs. Version 9 lists the chunks
/// generated whose animals are not born yet (`WorldMeta::unborn`, `mob::birth`): an older game
/// would never bear them. A world without the list has the animals of every chunk it saved.
pub const FORMAT_VERSION: u32 = 9;

/// The weather of a world as `world.ron` holds it: its kind and the ticks it has left.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct SavedWeather {
    pub kind: WeatherKind,
    pub ticks_left: u32,
}

/// What `world.ron` holds: everything about a world but its chunks and players.
#[derive(Serialize, Deserialize)]
pub struct WorldMeta {
    pub format_version: u32,
    pub name: String,
    pub seed: WorldSeed,
    pub time: u64,
    pub mobs: HashMap<MobId, ServerMob>,
    /// Missing from the worlds saved before items could lie on the ground. The former feature
    /// of the same kind wrote `item_stacks`, which is ignored.
    #[serde(default)]
    pub dropped_items: Vec<DroppedItem>,
    /// Missing from the worlds saved before the weather, which start clear.
    #[serde(default)]
    pub weather: Option<SavedWeather>,
    /// Missing from the worlds saved before the world types, which are of the default one,
    /// without villages.
    #[serde(default = "WorldGenSettings::legacy")]
    pub generation: WorldGenSettings,
    /// Missing from the worlds saved before the hostile mobs, which are normal.
    #[serde(default)]
    pub difficulty: Difficulty,
    /// The game mode a new player starts in. Missing from the worlds saved before it could be
    /// chosen, which are in survival.
    #[serde(default)]
    pub game_mode: GameMode,
    /// Whether the Ember Mother was beaten: she never comes back (`mob::boss`).
    #[serde(default)]
    pub boss_defeated: bool,
    /// The places whose guardian was beaten: it never comes back (`mob::guardians`). Missing
    /// from the worlds saved before the guardians.
    #[serde(default)]
    pub guardians_defeated: Vec<GuardianPlace>,
    /// The name of each block of the world, by the number its chunk files hold it as
    /// (`block_numbers`). Missing from the worlds saved before version 6, and from those
    /// converted from an older format, which read as `LEGACY_BLOCK_NAMES`.
    #[serde(default)]
    pub block_names: Option<Vec<String>>,
    /// The name of each item of the world, by the number its chest and furnace files hold it
    /// as (`block_numbers`). Missing from the worlds saved before version 7, and from those
    /// converted from an older format, which read as `LEGACY_ITEM_NAMES`.
    #[serde(default)]
    pub item_names: Option<Vec<String>>,
    /// The name of each kind of mob of the packs, by the number `n` its mobs hold it as
    /// (`MobKind::Pack(n)`). Missing from the worlds saved before version 8, which hold no
    /// such mob.
    #[serde(default)]
    pub mob_names: Option<Vec<String>>,
    /// The chunks generated whose animals are not born yet, until a player comes near
    /// (`mob::birth`). Missing from the worlds saved before version 9, whose saved chunks all
    /// have their animals in `mobs`.
    #[serde(default)]
    pub unborn: Vec<IVec3>,
    /// The cables strung between zipline posts (`shared::world::zipline`). Missing from the
    /// worlds saved before the ziplines, which have none; an older game leaves them out.
    #[serde(default)]
    pub ziplines: Vec<Zipline>,
    /// The overhead lines strung between power poles (`shared::world::power::lines`). Missing
    /// from the worlds saved before them, which have none, and written only when there are
    /// some, so a world without any reads the same in an older game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub power_lines: Vec<PowerLine>,
    /// The mobs of kinds no loaded pack defines, parked by the name of their kind until their
    /// pack is back (`OrphanedMob`). Missing from the worlds saved before it, and written only
    /// when there are some, so a world without any reads the same in an older game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub orphaned_mobs: Vec<OrphanedMob>,
    /// What the world was made with: its experience, modules, packs and rules
    /// (`WorldManifest`). Missing from the worlds made before the modules, which have everything
    /// on (`ActiveFeatures::all_default`), and written only when there is one, so a world
    /// without reads the same in an older game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<crate::features::WorldManifest>,
}

/// A mob of a kind of a pack that is not loaded (`MobKind::Pack`), kept aside rather than
/// lost: it is not in the world, and returns to it, with its id, under its kind's number in
/// the process, at the first load where a pack defines `kind_name` again. `mob.kind` is
/// meaningless while it is parked.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct OrphanedMob {
    pub id: MobId,
    /// The name of its kind (`Content::mob_names`).
    pub kind_name: String,
    pub mob: ServerMob,
}

impl WorldMeta {
    pub fn new(name: String, seed: WorldSeed, time: u64, mobs: HashMap<MobId, ServerMob>) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            name,
            seed,
            time,
            mobs,
            dropped_items: Vec::new(),
            weather: None,
            generation: WorldGenSettings::default(),
            difficulty: Difficulty::default(),
            game_mode: GameMode::default(),
            boss_defeated: false,
            guardians_defeated: Vec::new(),
            block_names: None,
            item_names: None,
            mob_names: None,
            unborn: Vec::new(),
            ziplines: Vec::new(),
            power_lines: Vec::new(),
            orphaned_mobs: Vec::new(),
            manifest: None,
        }
    }
}

/// The place of a guardian: its structure and the cell of its feet as it appears, which no two
/// structures share. What `Guardians::defeated` (`server/src/mob/guardians.rs`) remembers, saved in `world.ron`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
pub struct GuardianPlace {
    pub structure: String,
    pub feet: IVec3,
}

/// Writes `world.ron` of the world stored in `world_dir`.
pub fn write_meta(world_dir: &Path, meta: &WorldMeta) -> Result<(), Box<dyn std::error::Error>> {
    let serialized = ron::ser::to_string_pretty(meta, PrettyConfig::new())?;
    write_atomically(&world_dir.join(WORLD_FILE), serialized.as_bytes())?;
    Ok(())
}

/// Suffix of the temporary file an atomic write goes through.
pub const TEMPORARY_SUFFIX: &str = ".tmp";

/// Writes `contents` to `<path>.tmp`, syncs it, then renames it over `path`, so a crash
/// leaves either the old file or the new one, never a truncated one.
pub fn write_atomically(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(TEMPORARY_SUFFIX);
    let tmp_path = Path::new(&tmp_name);

    let mut file = File::create(tmp_path)?;
    file.write_all(contents)?;
    file.sync_all()?;
    std::fs::rename(tmp_path, path)
}
