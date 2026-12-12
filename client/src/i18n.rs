//! The languages of the game. Each has one file of `lang/` in the assets, `<code>.ron`, a map
//! from a key to its text; English is complete, and gives the text of a key another language
//! lacks. A text may hold parameters, `{name}`, filled by `trf`.
//!
//! The language chosen is global: `tr` and `trf` read it, so that the names of items and the
//! labels of enums need no resource. The UI looks a text up when it spawns or changes, never
//! every frame. The files are read at start (`load`); a dev build reads them again when one is
//! saved (`watch`). Adding a language: its file and a variant of `Language`.

use serde::{Deserialize, Serialize};
use shared::players::{armour::ArmourPiece, game_mode::DeathCause, progress::Achievement};
use shared::world::{Enchantment, ItemCategory, ItemId, ItemTag, ItemType, MobKind};
use std::collections::HashMap;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::RwLock;

#[cfg(feature = "dev")]
pub mod watch;

/// A language of the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    #[default]
    English,
    French,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::English, Language::French];

    fn index(self) -> usize {
        self as usize
    }

    /// Its code, as in `LANG` and the name of its file: `en`.
    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::French => "fr",
        }
    }

    /// Its name in itself, as the settings show it.
    pub fn native_name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::French => "Français",
        }
    }

    /// The language of a locale such as `fr-FR` or `fr_CA.UTF-8`: English unless it is one of ours.
    pub fn of_locale(locale: &str) -> Language {
        let code = locale.split(['-', '_', '.']).next().unwrap_or("");
        Language::ALL
            .into_iter()
            .find(|l| l.code().eq_ignore_ascii_case(code))
            .unwrap_or_default()
    }

    /// The language of the system, or English.
    pub fn of_system() -> Language {
        sys_locale::get_locale().map_or(Language::English, |l| Language::of_locale(&l))
    }
}

/// The folder of the language files in the assets folder.
pub fn lang_folder(assets_folder: &Path) -> PathBuf {
    assets_folder.join("lang")
}

/// The texts of a language, read from its file.
struct Table {
    texts: HashMap<String, String>,
}

/// The texts of every language, in the order of `Language::ALL`, and the names of the items.
/// Each reading of the files is leaked, so that the texts handed out stay valid when the files
/// are read again: a few hundred kilobytes for each save of a language file, in a dev build.
#[derive(Clone, Copy)]
struct Tables {
    languages: &'static [Table],
    /// The names of the engine items in each language, in the order of `ItemId::ENGINE`.
    item_names: &'static [Vec<&'static str>],
}

/// The tables in use, installed by `load` or `install`.
static TABLES: RwLock<Option<Tables>> = RwLock::new(None);

/// Reads the files of every language from `folder`, the `lang/` of an assets folder, with the
/// texts of the packs of that assets folder (`load_pack_translations`), or says which file of
/// `folder` cannot be read.
fn read(folder: &Path) -> Result<Tables, String> {
    let content_dir = shared::content::folder(folder.parent().unwrap_or(folder));
    read_with(folder, |language| {
        load_pack_translations(&content_dir, None, language.code())
    })
}

/// Reads the files of every language from `folder`, each completed by the texts `extra` gives
/// for its language: those of the packs (`load_pack_translations`). A key of `folder` wins over
/// the same key of `extra`, so that a pack cannot change a text of the game.
fn read_with(
    folder: &Path,
    extra: impl Fn(Language) -> HashMap<String, String>,
) -> Result<Tables, String> {
    let mut languages = Vec::with_capacity(Language::ALL.len());
    for language in Language::ALL {
        let path = folder.join(format!("{}.ron", language.code()));
        let source = shared::web_files::read_to_string(&path)
            .map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
        let mut texts: HashMap<String, String> = ron::from_str(&source)
            .map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
        for (key, text) in extra(language) {
            texts.entry(key).or_insert(text);
        }
        languages.push(Table { texts });
    }
    let languages: &'static [Table] = languages.leak();
    let item_names = Language::ALL
        .iter()
        .map(|&language| {
            ItemId::ENGINE
                .iter()
                .map(|item| {
                    lookup_in(languages, language, &format!("item.{item:?}")).unwrap_or("?")
                })
                .collect()
        })
        .collect::<Vec<_>>()
        .leak();
    Ok(Tables {
        languages,
        item_names,
    })
}

#[cfg(test)]
thread_local! {
    /// The tables a test installed, seen by its own thread only: the tests beside it keep
    /// those of the source tree.
    static INSTALLED_IN_TEST: std::cell::Cell<Option<Tables>> = const { std::cell::Cell::new(None) };
}

/// Puts `tables` in use: the UI spawned from now on shows their texts.
fn install(tables: Tables) {
    #[cfg(test)]
    INSTALLED_IN_TEST.set(Some(tables));
    #[cfg(not(test))]
    {
        *TABLES.write().unwrap_or_else(|poison| poison.into_inner()) = Some(tables);
    }
}

/// Reads the language files of the assets folder and puts them in use. The game cannot show a
/// word without them: a file missing or wrong stops it, naming the file.
///
/// The clients of the tests, whose assets folder is the source tree, leave the tables to
/// `tables`, read once for the whole process.
pub fn load(assets_folder: &Path) {
    if cfg!(test) {
        return;
    }
    let folder = lang_folder(assets_folder);
    install(read(&folder).unwrap_or_else(|e| panic!("{e}")));
}

/// The texts in the language `lang_code` of the packs beside the base game's folder
/// `content_dir` (`discover_pack_manifests`), of those `enabled_packs` names by id when it is
/// given. Each pack keeps them in `<pack>/<assets.lang>/<code>.ron`, `lang/` by default, a map
/// from a key to its text as the game's files are. The keys are those of the pack's English
/// file, so that every language has the same: a text its file of `lang_code` lacks is the
/// English one. A file that cannot be read is left out with a warning, never stopping the game;
/// when two packs write a key, the first in the order of their folders wins.
pub fn load_pack_translations(
    content_dir: &Path,
    enabled_packs: Option<&[String]>,
    lang_code: &str,
) -> HashMap<String, String> {
    let packs = match shared::content::discover_pack_manifests(content_dir) {
        Ok(packs) => packs,
        Err(e) => {
            bevy::log::warn!("The language files of the packs are not read: {e}");
            return HashMap::new();
        }
    };
    let read_file = |path: &Path| -> Option<HashMap<String, String>> {
        let source = shared::web_files::read_to_string(path).ok()?;
        ron::from_str(&source)
            .inspect_err(|e| bevy::log::warn!("{} cannot be read: {e}", path.display()))
            .ok()
    };
    let mut texts = HashMap::new();
    // the first is the base game, whose texts are those of the assets' `lang/`
    for pack in packs.iter().skip(1) {
        if enabled_packs.is_some_and(|enabled| !enabled.contains(&pack.manifest.id)) {
            continue;
        }
        let folder = pack
            .path
            .join(pack.manifest.assets.lang.as_deref().unwrap_or("lang"));
        let Some(english) = read_file(&folder.join("en.ron")) else {
            continue;
        };
        let mut own = if lang_code == "en" {
            HashMap::new()
        } else {
            read_file(&folder.join(format!("{lang_code}.ron"))).unwrap_or_default()
        };
        for (key, text) in english {
            let text = own.remove(&key).unwrap_or(text);
            texts.entry(key).or_insert(text);
        }
    }
    texts
}

/// The tables in use. The tests, for which `load` reads nothing, read those of the source tree.
fn tables() -> Tables {
    #[cfg(test)]
    if let Some(tables) = INSTALLED_IN_TEST.get() {
        return tables;
    }
    if let Some(tables) = *TABLES.read().unwrap_or_else(|poison| poison.into_inner()) {
        return tables;
    }
    #[cfg(test)]
    {
        let mut installed = TABLES.write().unwrap_or_else(|poison| poison.into_inner());
        *installed.get_or_insert_with(|| {
            let data = shared::paths::source_assets();
            read(&lang_folder(&data)).unwrap_or_else(|e| panic!("{e}"))
        })
    }
    #[cfg(not(test))]
    panic!("a text was looked up before the language files were loaded (`i18n::load`)")
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
thread_local! {
    static OVERRIDE: std::cell::Cell<Option<Language>> = const { std::cell::Cell::new(None) };
}

/// The language the game is in.
pub fn language() -> Language {
    #[cfg(test)]
    if let Some(language) = OVERRIDE.with(|o| o.get()) {
        return language;
    }
    Language::ALL[CURRENT.load(Ordering::Relaxed)]
}

/// Puts the game in `language`. The UI shown already changes when it is spawned again.
pub fn set_language(language: Language) {
    CURRENT.store(language.index(), Ordering::Relaxed);
}

/// Runs `f` with the texts of `language`, on this thread only: the tests of another language,
/// beside those in English. The language is that of the thread again once `f` returns or
/// panics.
///
/// While `f` waits in a scope of Bevy's compute pool (the systems of its app, a `par_iter`),
/// this thread may run the tasks of other tests too, which then read `language`: a test whose
/// texts are spelt by the systems of its app runs them on its own thread
/// (`on_the_test_thread`).
#[cfg(test)]
pub fn in_language<T>(language: Language, f: impl FnOnce() -> T) -> T {
    /// Puts back the language the thread had, even when `f` panics.
    struct Restore(Option<Language>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OVERRIDE.with(|o| o.set(self.0));
        }
    }
    let _restore = Restore(OVERRIDE.with(|o| o.replace(Some(language))));
    f()
}

/// Runs every schedule of `app` on the thread that updates it, never on the compute pool, whose
/// threads, and those of the tests waiting in it, may be in another language (`in_language`):
/// for the apps of the tests whose systems spell texts. Call it once the app has its schedules.
#[cfg(test)]
pub fn on_the_test_thread(app: &mut bevy::app::App) {
    use bevy::ecs::schedule::{Schedules, SingleThreadedExecutor};
    let mut schedules = app.world_mut().resource_mut::<Schedules>();
    for (_, schedule) in schedules.iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }
}

fn lookup(language: Language, key: &str) -> Option<&'static str> {
    lookup_in(tables().languages, language, key)
}

/// The text of `key` in `language` among `languages`, or in English when it lacks it.
fn lookup_in(languages: &'static [Table], language: Language, key: &str) -> Option<&'static str> {
    languages[language.index()]
        .texts
        .get(key)
        .or_else(|| languages[Language::English.index()].texts.get(key))
        .map(String::as_str)
}

/// The keys of English starting with `prefix`, in order.
#[cfg(test)]
pub fn keys_with_prefix(prefix: &str) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = tables().languages[Language::English.index()]
        .texts
        .keys()
        .filter(|k| k.starts_with(prefix))
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

/// The text of `key` in the language of the game, the English one when it lacks it, or the key
/// itself when English lacks it too.
pub fn tr(key: &str) -> &str {
    lookup(language(), key).unwrap_or(key)
}

/// The text of `key` in the language of the game, the English one when it lacks it, or `None`
/// when English lacks it too: for a text that may be missing (the name of a tool of Claude), and
/// for the tests, which name a key that must exist (`L::lang`).
pub fn tr_known(key: &str) -> Option<&'static str> {
    lookup(language(), key)
}

/// The English text of `key`, or the key itself when English lacks it: what a server, which
/// writes its answers in English, says.
pub fn english(key: &str) -> &str {
    lookup(Language::English, key).unwrap_or(key)
}

/// The text of `english` in the group `group`, keyed by its English text: `hint.Move`. For the
/// short words of the key hints, written in many constants; `english` itself when there is none.
pub fn tr_as<'a>(group: &str, english: &'a str) -> &'a str {
    lookup(language(), &format!("{group}.{english}")).unwrap_or(english)
}

/// The text of `key` with its parameters `{name}` replaced by their values.
pub fn trf(key: &str, args: &[(&str, &dyn Display)]) -> String {
    fill(tr(key), args)
}

/// A text of a mod (`LangText`): the text of its key, its parameters `{0}`, `{1}`... replaced by
/// its arguments in order, each translated when it is a key too (the name of a game,
/// `replica.name`).
pub fn tr_lang(text: &shared::messages::LangText) -> String {
    let names: Vec<String> = (0..text.args.len()).map(|at| at.to_string()).collect();
    let values: Vec<&str> = text.args.iter().map(|arg| tr(arg)).collect();
    let args: Vec<(&str, &dyn Display)> = names
        .iter()
        .zip(&values)
        .map(|(name, arg)| (name.as_str(), arg as &dyn Display))
        .collect();
    trf(&text.key, &args)
}

/// A line of the server itself (`ServerToClientMessage::SystemChat`): the text of its key, its
/// parameters `{0}`, `{1}`... replaced by its arguments as they are (names and reasons are not
/// keys), but for the answer of a command, given in the language of the game when it is known.
pub fn tr_system(text: &shared::messages::LangText) -> String {
    let names: Vec<String> = (0..text.args.len()).map(|at| at.to_string()).collect();
    let values: Vec<String> = text
        .args
        .iter()
        .map(|arg| translate_server_answer(arg).unwrap_or_else(|| arg.clone()))
        .collect();
    let args: Vec<(&str, &dyn Display)> = names
        .iter()
        .zip(&values)
        .map(|(name, arg)| (name.as_str(), arg as &dyn Display))
        .collect();
    trf(&text.key, &args)
}

/// `template` with its parameters `{name}` replaced by their values; an unknown one stays. A
/// parameter `{name:<N}` or `{name:>N}` is its value padded with spaces to `N` characters, on
/// the right or on the left, its colour tags not counted (`shared::markup`): the columns of a
/// side panel, aligned in each language once translated.
pub fn fill(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                let (name, width) = parameter(&after[..close]);
                match args.iter().find(|(n, _)| *n == name) {
                    Some((_, value)) => {
                        let value = value.to_string();
                        let padding = match width {
                            Some((_, width)) => {
                                width.saturating_sub(shared::markup::plain(&value).chars().count())
                            }
                            None => 0,
                        };
                        let spaces = " ".repeat(padding);
                        match width {
                            Some(('>', _)) => {
                                out.push_str(&spaces);
                                out.push_str(&value);
                            }
                            _ => {
                                out.push_str(&value);
                                out.push_str(&spaces);
                            }
                        }
                    }
                    None => out.push_str(&rest[open..open + close + 2]),
                }
                rest = &after[close + 1..];
            }
            None => {
                out.push_str(&rest[open..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// The name of a parameter `name`, `name:<N` or `name:>N`, and its alignment and width.
fn parameter(inside: &str) -> (&str, Option<(char, usize)>) {
    if let Some((name, spec)) = inside.split_once(':') {
        let mut chars = spec.chars();
        if let Some(align @ ('<' | '>')) = chars.next() {
            if let Ok(width) = chars.as_str().parse() {
                return (name, Some((align, width)));
            }
        }
    }
    (inside, None)
}

/// The name of `item` in the language of the game.
pub fn item_name(item: ItemId) -> &'static str {
    // the name its content file gives it, before that of the language files
    let written = item.display_name().and_then(|name| match language() {
        Language::English => name.en.as_deref(),
        Language::French => name.fr.as_deref(),
    });
    if let Some(name) = written {
        return name;
    }
    match tables().item_names[language().index()].get(item.index()) {
        Some(name) => name,
        // an item only the content files define: its name in the files, without a text
        None => lookup(language(), &format!("item.{item:?}"))
            .or_else(|| item.content_name())
            .unwrap_or("?"),
    }
}

/// What `item` is for, in one plain sentence, for its tooltip in the inventory, the item browser
/// and the trades: its own (`summary.Elytra`), else that of its family. None for an ordinary
/// block or material.
pub fn item_summary(item: ItemId) -> Option<&'static str> {
    let of = |key: &str| lookup(language(), key);
    if let Some(own) = of(&format!("summary.{item:?}")) {
        return Some(own);
    }
    match item {
        ItemId::Shield => return of("inventory.shield"),
        ItemId::Crossbow => return of("inventory.crossbow"),
        ItemId::Bolt => return of("inventory.bolt"),
        _ => {}
    }
    if let Some(piece) = item.worn_piece() {
        return of(&format!("summary.armour.{piece:?}"));
    }
    if let Some(tool) = item.tool() {
        return of(&format!("summary.tool.{:?}", tool.kind));
    }
    if let Some(potion) = item.potion() {
        return of(if potion.splash {
            "inventory.potion.splash"
        } else {
            "summary.potion"
        });
    }
    let bedroll = matches!(item.get_default_type(), ItemType::Block(block) if block.is_bedroll());
    let family = [
        (item.accessory().is_some(), "summary.accessory"),
        (item.is_buckle(), "inventory.buckle"),
        (item.horse_armour().is_some(), "summary.horse_armour"),
        (item.food_value().is_some(), "summary.food"),
        (item.spawned_mob().is_some(), "summary.spawn_egg"),
        (bedroll, "summary.bedroll"),
    ];
    let (_, key) = family.into_iter().find(|(is, _)| *is)?;
    of(key)
}

/// The text of a key built at run time, such as `mob.Fox`: "?" when no language has it.
fn tr_built(key: String) -> &'static str {
    lookup(language(), &key).unwrap_or("?")
}

/// The name of a status effect.
pub fn effect_kind_name(kind: shared::players::effects::EffectKind) -> &'static str {
    tr_built(format!("effect.{kind:?}"))
}

/// The name of a mob, an animal or a villager; of a kind of a pack, the name its content file
/// gives it in the language, else its name in the files.
pub fn mob_name(kind: MobKind) -> &'static str {
    if kind.is_scripted() {
        return pack_mob_name(shared::content::content(), kind, language());
    }
    tr_built(format!("mob.{kind:?}"))
}

/// The name of the pack kind `kind` of `content` in `language` (`mob_name`).
fn pack_mob_name(
    content: &'static shared::content::Content,
    kind: MobKind,
    language: Language,
) -> &'static str {
    let written = content
        .mob(kind)
        .display
        .as_ref()
        .and_then(|name| match language {
            Language::English => name.en.as_deref(),
            Language::French => name.fr.as_deref(),
        });
    written
        .or_else(|| content.mob_names.get(kind.index()).map(String::as_str))
        .unwrap_or("?")
}

pub fn achievement_title(achievement: Achievement) -> &'static str {
    tr_built(format!("achievement.{achievement:?}.title"))
}

pub fn achievement_goal(achievement: Achievement) -> &'static str {
    tr_built(format!("achievement.{achievement:?}.goal"))
}

pub fn enchantment_name(enchantment: Enchantment) -> &'static str {
    tr_built(format!("enchantment.{enchantment:?}"))
}

/// Its name and its level: "Efficiency II".
pub fn enchantment_title(enchantment: Enchantment, level: u32) -> String {
    let numeral = ["", " I", " II", " III"];
    let numeral = numeral.get(level as usize).copied().unwrap_or_default();
    format!("{}{numeral}", enchantment_name(enchantment))
}

/// What it does at `level`, in a few words: "+100 % mining speed".
pub fn enchantment_effect(enchantment: Enchantment, level: u32) -> String {
    fill(
        tr_built(format!("enchantment.{enchantment:?}.effect")),
        &[("n", &enchantment.amount(level))],
    )
}

pub fn armour_piece_name(piece: ArmourPiece) -> &'static str {
    tr_built(format!("armour.{piece:?}"))
}

pub fn category_name(category: ItemCategory) -> &'static str {
    tr_built(format!("category.{category:?}"))
}

pub fn tag_name(tag: ItemTag) -> &'static str {
    tr_built(format!("tag.{tag:?}"))
}

/// A move an accessory grants and its input, `key` the one it is made with: "Roll — press Z just
/// before a hard landing".
pub fn accessory_move(granted: shared::players::accessories::AccessoryMove, key: &str) -> String {
    fill(
        tr_built(format!("accessory.move.{granted:?}")),
        &[("key", &key)],
    )
}

/// The line of the death screen, naming the player who shot or struck when it is known.
pub fn death_message(cause: DeathCause, shooter: Option<&str>) -> String {
    match (cause, shooter) {
        (DeathCause::Shot(_), Some(name)) => trf("death.shot_by", &[("name", &name)]),
        (DeathCause::Slain(_), Some(name)) => trf("death.slain_by", &[("name", &name)]),
        // the kinds of the packs have a line for them all, which names them
        (DeathCause::Mob(kind) | DeathCause::ThrownOff(kind), _) if kind.is_scripted() => {
            trf("death.mob.other", &[("mob", &mob_name(kind))])
        }
        (DeathCause::Mob(kind), _) => tr_built(format!("death.mob.{kind:?}")).to_string(),
        (DeathCause::ThrownOff(kind), _) => tr_built(format!("death.thrown.{kind:?}")).to_string(),
        // each blow is one family's, whose name its line says
        (DeathCause::Giant(_, blow), _) => tr_built(format!("death.giant.{blow:?}")).to_string(),
        (DeathCause::Shot(_), None) => tr("death.Shot").to_string(),
        (DeathCause::Slain(_), None) => tr("death.Slain").to_string(),
        (cause, _) => tr_built(format!("death.{cause:?}")).to_string(),
    }
}

/// `text` in lower case without its accents, to compare what a player types with a name.
pub fn folded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let plain = match c {
            'à' | 'â' | 'ä' | 'á' | 'å' | 'À' | 'Â' | 'Ä' | 'Á' | 'Å' => "a",
            'ç' | 'Ç' => "c",
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => "e",
            'î' | 'ï' | 'í' | 'Î' | 'Ï' | 'Í' => "i",
            'ô' | 'ö' | 'ó' | 'Ô' | 'Ö' | 'Ó' => "o",
            'ù' | 'û' | 'ü' | 'ú' | 'Ù' | 'Û' | 'Ü' | 'Ú' => "u",
            'ÿ' | 'Ÿ' => "y",
            'ñ' | 'Ñ' => "n",
            'œ' | 'Œ' => "oe",
            'æ' | 'Æ' => "ae",
            '’' => "'",
            _ => {
                out.extend(c.to_lowercase());
                continue;
            }
        };
        out.push_str(plain);
    }
    out
}

/// The answer of the server `content` in the language of the game, when it is one of the
/// answers `server.*` of the English file; `None` for another, such as a mod's, or that of a
/// server of another version, which stay as they came.
///
/// A parameter named `item` holds an item as the server writes it, `OakLog` or `oak_log`, and
/// is given its name; the value of another is replaced by `server.word.<value>` when there is one.
pub fn translate_server_answer(content: &str) -> Option<String> {
    let english = &tables().languages[Language::English.index()].texts;
    let mut templates: Vec<(&String, &String)> = english
        .iter()
        .filter(|(key, _)| key.starts_with("server.") && !key.starts_with("server.word."))
        .collect();
    // the longest first: "Gave {n} {item}, {lost} did not fit" before "Gave {n} {item}"
    templates.sort_by_key(|(key, template)| (std::cmp::Reverse(literal_length(template)), *key));
    for (key, template) in templates {
        let Some(values) = parse(template, content) else {
            continue;
        };
        let translated: Vec<(&str, String)> = values
            .iter()
            .map(|(name, value)| (*name, translate_value(name, value)))
            .collect();
        let args: Vec<(&str, &dyn Display)> = translated
            .iter()
            .map(|(name, value)| (*name, value as &dyn Display))
            .collect();
        return Some(trf(key, &args));
    }
    None
}

fn translate_value(name: &str, value: &str) -> String {
    if name == "item" {
        if let Some(item) = ItemId::from_name(value) {
            return item_name(item).to_string();
        }
    }
    let key = format!("server.word.{value}");
    match lookup(language(), &key) {
        Some(word) => word.to_string(),
        None => value.to_string(),
    }
}

fn literal_length(template: &str) -> usize {
    let mut length = 0;
    let mut inside = false;
    for c in template.chars() {
        match c {
            '{' => inside = true,
            '}' => inside = false,
            _ if !inside => length += 1,
            _ => {}
        }
    }
    length
}

/// The values of the parameters of `template` in `text`, when `text` is `template` filled. A
/// parameter takes the shortest text before the literal that follows it, the last one all
/// that is left; none is empty.
fn parse<'t>(template: &'t str, text: &str) -> Option<Vec<(&'t str, String)>> {
    let mut values = Vec::new();
    let mut rest = text;
    let mut pattern = template;
    let mut pending: Option<&str> = None;
    loop {
        let (literal, next) = match pattern.find('{') {
            Some(open) => (&pattern[..open], Some(open)),
            None => (pattern, None),
        };
        match pending.take() {
            None => rest = rest.strip_prefix(literal)?,
            Some(name) if next.is_none() && literal.is_empty() => {
                if rest.is_empty() {
                    return None;
                }
                values.push((name, rest.to_string()));
                rest = "";
            }
            Some(name) => {
                let at = if next.is_none() {
                    // the end of the text
                    rest.strip_suffix(literal).map(|v| v.len())?
                } else {
                    rest.find(literal)?
                };
                if at == 0 || literal.is_empty() {
                    return None;
                }
                values.push((name, rest[..at].to_string()));
                rest = &rest[at + literal.len()..];
            }
        }
        let Some(open) = next else {
            return rest.is_empty().then_some(values);
        };
        let close = pattern[open..].find('}')? + open;
        pending = Some(&pattern[open + 1..close]);
        pattern = &pattern[close + 1..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn keys(language: Language) -> BTreeSet<&'static str> {
        tables().languages[language.index()]
            .texts
            .keys()
            .map(String::as_str)
            .collect()
    }

    /// The names of the parameters of `text`, without their widths: a language may give a
    /// column another width (`{2:<9}`).
    fn parameters(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|part| part.split_once('}').map(|(inside, _)| parameter(inside).0))
            .collect()
    }

    #[test]
    fn a_pack_kind_is_named_in_the_language_else_by_its_name() {
        let mut content = shared::content::content().clone();
        content.mob_names.truncate(MobKind::ALL.len());
        content.mobs.truncate(MobKind::ALL.len());
        let mut moth = content.mob(MobKind::Fox).clone();
        moth.display = Some(shared::content::DisplayName {
            en: Some("Probe Moth".to_string()),
            fr: None,
        });
        content.mob_names.push("probe_moth".to_string());
        content.mobs.push(moth);
        let content: &'static _ = Box::leak(Box::new(content));
        let moth = MobKind::Pack(0);
        assert_eq!(
            pack_mob_name(content, moth, Language::English),
            "Probe Moth"
        );
        assert_eq!(pack_mob_name(content, moth, Language::French), "probe_moth");
        // and the line of its death names it
        let line = |language| in_language(language, || trf("death.mob.other", &[("mob", &"Moth")]));
        assert_eq!(line(Language::English), "Moth was the end of you");
        assert_eq!(line(Language::French), "Moth a eu raison de vous");
    }

    #[test]
    fn every_language_has_the_keys_of_english_and_no_other() {
        let english = keys(Language::English);
        for language in Language::ALL {
            let theirs = keys(language);
            let unknown: Vec<_> = theirs.difference(&english).collect();
            assert!(
                unknown.is_empty(),
                "{language:?} has keys English lacks: {unknown:?}"
            );
            let missing: Vec<_> = english.difference(&theirs).collect();
            assert!(missing.is_empty(), "{language:?} lacks {missing:?}");
            for key in theirs {
                let text = &tables().languages[language.index()].texts[key];
                let english = &tables().languages[0].texts[key];
                assert_eq!(
                    parameters(text),
                    parameters(english),
                    "{language:?}: the parameters of {key}"
                );
            }
        }
    }

    /// A key written twice in a file is read once, its last text hiding the first.
    #[test]
    fn no_language_file_writes_a_key_twice() {
        for language in Language::ALL {
            let path = shared::paths::source_assets().join(format!("lang/{}.ron", language.code()));
            let source = std::fs::read_to_string(&path).unwrap();
            let mut seen = BTreeSet::new();
            let twice: Vec<&str> = source
                .lines()
                .filter_map(|line| line.trim_start().strip_prefix('"')?.split('"').next())
                .filter(|key| !seen.insert(*key))
                .collect();
            assert!(twice.is_empty(), "{language:?} writes twice {twice:?}");
        }
    }

    #[test]
    fn all_that_is_worn_wielded_or_used_says_what_it_is_for_in_every_language() {
        for language in Language::ALL {
            in_language(language, || {
                for item in ItemId::all().filter(|item| !item.is_placeholder()) {
                    let worn = item.worn_piece().is_some() || item.horse_armour().is_some();
                    let wielded = item.tool().is_some() || item.durability().is_some();
                    let used = item.food_value().is_some() || item.potion().is_some();
                    if worn || wielded || used || item.accessory().is_some() || item.is_buckle() {
                        let summary = item_summary(item).unwrap_or_default();
                        assert!(!summary.is_empty(), "{language:?}: {item:?}");
                    }
                    // a move alone does not tell one accessory of the game from another
                    if item.accessory().is_some() {
                        assert_ne!(item_summary(item), lookup(language, "summary.accessory"));
                    }
                }
                assert_eq!(item_summary(ItemId::Dirt), None);
            });
        }
    }

    #[test]
    fn every_summary_is_of_an_item_or_of_a_family() {
        let items: BTreeSet<String> = ItemId::all().map(|item| format!("{item:?}")).collect();
        for key in keys_with_prefix("summary.") {
            let of = &key["summary.".len()..];
            let family = of.starts_with(char::is_lowercase);
            assert!(family || items.contains(of), "{key} is of no item");
        }
    }

    #[test]
    fn every_item_has_a_name_in_every_language() {
        for language in Language::ALL {
            for item in ItemId::ENGINE {
                assert!(
                    tables().languages[language.index()]
                        .texts
                        .contains_key(&format!("item.{item:?}")),
                    "{language:?} has no name for {item:?}"
                );
            }
        }
    }

    /// A cause without its line showed "?" on the death screen: a mob of the engine, a fall it
    /// threw the player into, or a giant's blow.
    #[test]
    fn every_death_by_a_mob_or_a_giant_has_its_line_in_every_language() {
        use shared::world::giants::GiantBlow;
        let mobs = MobKind::ALL.into_iter().filter(|kind| !kind.is_scripted());
        let causes: Vec<DeathCause> = mobs
            .flat_map(|kind| [DeathCause::Mob(kind), DeathCause::ThrownOff(kind)])
            .chain(GiantBlow::ALL.map(|blow| DeathCause::Giant(MobKind::Titan, blow)))
            .collect();
        for language in Language::ALL {
            for &cause in &causes {
                let line = in_language(language, || death_message(cause, None));
                assert_ne!(line, "?", "{language:?} has no line for {cause:?}");
            }
        }
    }

    #[test]
    fn the_parameters_of_a_text_of_a_mod_that_are_keys_are_translated() {
        let text = shared::messages::LangText {
            key: "party.follow".to_string(),
            args: vec!["Alex".to_string(), "replica.name".to_string()],
        };
        let said = in_language(Language::French, || tr_lang(&text));
        assert_eq!(said, "Tu suis Alex vers Réplique");
        let said = in_language(Language::English, || tr_lang(&text));
        assert_eq!(said, "Following Alex to Replica");
    }

    #[test]
    fn a_missing_key_falls_back_on_english_then_on_itself() {
        assert_eq!(
            lookup(Language::French, "home.quit_confirm"),
            Some("Quitter")
        );
        // a key French would lack is looked up in English
        let english = &tables().languages[0].texts;
        let french = &tables().languages[1].texts;
        let key = english.keys().next().unwrap();
        assert!(french.contains_key(key));
        in_language(Language::French, || {
            assert_eq!(tr("no.such.key"), "no.such.key");
        });
        assert_eq!(fill("{a} and {b}", &[("a", &1)]), "1 and {b}");
    }

    #[test]
    fn a_parameter_with_a_width_is_padded_without_its_colour_tags() {
        assert_eq!(fill("[{0:<5}]", &[("0", &"ab")]), "[ab   ]");
        assert_eq!(fill("[{0:>4}]", &[("0", &7)]), "[   7]");
        // a value longer than the width stays whole
        assert_eq!(fill("[{0:<2}]", &[("0", &"abcd")]), "[abcd]");
        // the tags of colour take no column
        assert_eq!(
            fill("[{0:<4}]", &[("0", &"{ember}ab{/}")]),
            "[{ember}ab{/}  ]"
        );
        // an unknown one, or a tag, stays as it is
        assert_eq!(fill("{x:<3}{ember}", &[]), "{x:<3}{ember}");
    }

    #[test]
    fn the_language_changes_the_texts_and_the_names() {
        assert_eq!(item_name(ItemId::OakLog), "Oak Log");
        in_language(Language::French, || {
            assert_eq!(language(), Language::French);
            assert_eq!(tr("home.quit_confirm"), "Quitter");
            assert_eq!(item_name(ItemId::OakLog), "Bûche de chêne");
        });
        assert_eq!(tr("home.quit_confirm"), "Quit");
    }

    /// Set in the process `a_name_written_in_a_content_file_shows_in_the_language_of_the_game`
    /// starts, which installs content other than the game's.
    const OWN_PROCESS: &str = "RUSTCRAFT_I18N_CONTENT_NAME";

    #[test]
    fn a_name_written_in_a_content_file_shows_in_the_language_of_the_game() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "i18n::tests::with_a_block_named_in_its_file",
                "--ignored",
                "--quiet",
            ])
            .env(OWN_PROCESS, "1")
            .status()
            .unwrap();
        assert!(status.success(), "see the output of the child process");
    }

    #[test]
    #[ignore = "run alone, in its own process, by the test above"]
    fn with_a_block_named_in_its_file() {
        assert!(std::env::var_os(OWN_PROCESS).is_some(), "installs content");
        let folder = tempfile::tempdir().unwrap();
        let game = shared::paths::source_assets().join("content/rustcraft");
        for entry in std::fs::read_dir(game).unwrap() {
            let path = entry.unwrap().path();
            std::fs::copy(&path, folder.path().join(path.file_name().unwrap())).unwrap();
        }
        std::fs::write(
            folder.path().join("amber.ron"),
            r#"(
                blocks: {"amber": (name: (en: "Amber", fr: "Ambre"))},
                items: {"amber_shard": (name: (en: "Amber Shard"))},
            )"#,
        )
        .unwrap();
        shared::content::install(shared::content::Content::load(folder.path()).unwrap());
        let block_item = ItemId::from_name("amber").unwrap();
        let shard = ItemId::from_name("amber_shard").unwrap();

        // the name of a block serves its item
        assert_eq!(item_name(block_item), "Amber");
        assert_eq!(item_name(shard), "Amber Shard");
        in_language(Language::French, || {
            assert_eq!(item_name(block_item), "Ambre");
            // a language the file leaves out: the content name, as the language files lack it
            assert_eq!(item_name(shard), "amber_shard");
            // an engine item keeps the name of the language files
            assert_eq!(item_name(ItemId::OakLog), "Bûche de chêne");
        });
    }

    #[test]
    fn a_locale_gives_its_language_or_english() {
        assert_eq!(Language::of_locale("fr_FR.UTF-8"), Language::French);
        assert_eq!(Language::of_locale("fr-CA"), Language::French);
        assert_eq!(Language::of_locale("en-GB"), Language::English);
        assert_eq!(Language::of_locale("de-DE"), Language::English);
        assert_eq!(Language::of_locale(""), Language::English);
    }

    #[test]
    fn names_are_compared_without_case_or_accents() {
        assert_eq!(folded("Bûche de Chêne"), "buche de chene");
        assert_eq!(folded("Œuf"), "oeuf");
    }

    #[test]
    fn a_line_of_the_server_keeps_its_names_and_translates_the_answers() {
        let line = |key: &str, args: &[&str]| shared::messages::LangText {
            key: key.to_string(),
            args: args.iter().map(|arg| arg.to_string()).collect(),
        };
        in_language(Language::French, || {
            // a name that is a key stays a name
            assert_eq!(
                tr_system(&line("chat.system.joined", &["chat.server"])),
                "chat.server a rejoint la partie"
            );
            assert_eq!(
                tr_system(&line(
                    "chat.system.feedback",
                    &["alice", "Time set to night"]
                )),
                "[alice : Heure réglée sur la nuit]"
            );
        });
    }

    #[test]
    fn the_known_answers_of_the_server_are_translated() {
        in_language(Language::French, || {
            assert_eq!(
                translate_server_answer("Gave 3 OakLog").as_deref(),
                Some("3 Bûche de chêne donnés")
            );
            assert_eq!(
                translate_server_answer("Gave 3 OakLog, 2 did not fit in the inventory").as_deref(),
                Some("3 Bûche de chêne donnés, 2 ne tenaient pas dans l’inventaire")
            );
            assert_eq!(
                translate_server_answer("Time set to night").as_deref(),
                Some("Heure réglée sur la nuit")
            );
            assert_eq!(
                translate_server_answer("Unknown command: /fly").as_deref(),
                Some("Commande inconnue : /fly")
            );
            // a mod's answer stays as it came
            assert_eq!(translate_server_answer("Hello from my mod"), None);
        });
        assert_eq!(
            translate_server_answer("Time set to night").as_deref(),
            Some("Time set to night")
        );
    }

    #[test]
    fn the_texts_of_a_pack_load_and_fall_back_on_its_english() {
        let content = tempfile::tempdir().unwrap();
        let base = content.path().join("rustcraft");
        let pack = content.path().join("glow");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(pack.join("lang")).unwrap();
        std::fs::write(
            pack.join(shared::content::manifest::PACK_FILE),
            r#"id = "glow"
version = "1.0.0"
name = { en = "Glow", fr = "Lueur" }"#,
        )
        .unwrap();
        std::fs::write(
            pack.join("lang/en.ron"),
            r#"{"glow.title": "Glowcaps", "glow.hint": "Mind the spores"}"#,
        )
        .unwrap();
        std::fs::write(
            pack.join("lang/fr.ron"),
            r#"{"glow.title": "Luisants", "glow.extra": "Sans anglais"}"#,
        )
        .unwrap();
        let english = load_pack_translations(&base, None, "en");
        assert_eq!(english.len(), 2);
        assert_eq!(english["glow.title"], "Glowcaps");
        let french = load_pack_translations(&base, None, "fr");
        assert_eq!(french["glow.title"], "Luisants");
        assert_eq!(french["glow.hint"], "Mind the spores");
        // a key English lacks is not read, so that every language has the same keys
        assert!(!french.contains_key("glow.extra"));
        // a pack off is not read
        let none: &[String] = &[];
        assert!(load_pack_translations(&base, Some(none), "en").is_empty());
        let on = ["glow".to_string()];
        assert_eq!(load_pack_translations(&base, Some(&on), "fr").len(), 2);
        // the game's texts win over those of a pack
        let lang = tempfile::tempdir().unwrap();
        for language in Language::ALL {
            let code = language.code();
            std::fs::write(
                lang.path().join(format!("{code}.ron")),
                format!(r#"{{"glow.title": "Game {code}"}}"#),
            )
            .unwrap();
        }
        let tables = read_with(lang.path(), |language| {
            load_pack_translations(&base, None, language.code())
        })
        .unwrap();
        let french = &tables.languages[Language::French.index()].texts;
        assert_eq!(french["glow.title"], "Game fr");
        assert_eq!(french["glow.hint"], "Mind the spores");
    }
}
