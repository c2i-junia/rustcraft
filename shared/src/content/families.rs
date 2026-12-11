//! The families of a content file (`docs/rfcs/content-registry.md`, 2.3): definitions written
//! once for each member of a list, such as the slabs and stairs of each wood.
//!
//! ```ron
//! families: [
//!     (
//!         each: {"w": ["oak", "spruce"]},
//!         blocks: {"{w}_slab": (like: "{w}_planks", palette: (form: Slab, base: "{w}_planks",
//!                  item: "{w}_slab"), faces: (all: "{W}Planks"))},
//!         recipes: [(out: "{w}_slab", count: 6, pattern: ["PPP"], key: {'P': "{w}_planks"})],
//!         fuel: {"{w}_slab": 150},
//!     ),
//! ]
//! ```
//!
//! Each member is a word of each list of `each`, the lists read side by side, so that `each:
//! {"r": ["stone", "brick"], "m": ["stone", "brick_wall"]}` has two members. In every name and
//! every text of the definitions, `{w}` stands for the word of the member and `{W}` for its Rust
//! name (`OakPlanks` for `oak_planks`). The substitution is made on the definitions as read,
//! before they are checked, which is the text of the file read for each member; `ron` 0.6 reads
//! a value without the names of its variants, so it cannot be made on a `ron::Value`.
//!
//! A family adds its blocks, items, tags, smelting and fuel to its file, and its recipes after
//! those of the file, member after member. What a member does not have, the family's `except`
//! names: no block, item, recipe, smelting or fuel of that name is made. A block or an item a
//! file writes out under the name a family gives it, or under one of its `aliases`, is the
//! file's: the family's is dropped, as for a member whose block is not like the others (the oak
//! door is `door`), while its recipes stay. A recipe a file writes out with the same output and
//! cells (whatever letters stand for them) is the file's too: the oak planks recipe stays where
//! `crafting.ron` has it, and a new wood has the one the family writes. A file's recipe of
//! another count than the family's is told (`Replaced`).

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::files::{BlockDef, ContentError, ContentFile, ItemDef, Named};
use super::recipes::{FuelDef, RecipeDef, TagDef};
use crate::utils::pascal_case;

/// A family in a file: its members, then the definitions written for each.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct FamilyDef {
    /// The words of the members, by the name each stands for between braces.
    pub each: BTreeMap<String, Vec<String>>,
    /// The names, once a member's words are in them, that the family does not make.
    #[serde(default)]
    pub except: Vec<String>,
    #[serde(default)]
    pub blocks: Named<BlockDef>,
    #[serde(default)]
    pub items: Named<ItemDef>,
    /// Each member adds the items it names to the tag, in the order of the members.
    #[serde(default)]
    pub tags: Named<TagDef>,
    #[serde(default)]
    pub recipes: Vec<RecipeDef>,
    #[serde(default)]
    pub smelting: Vec<(String, String)>,
    #[serde(default)]
    pub fuel: Named<FuelDef>,
}

/// What can have its texts written for a member: each text a definition holds, the names it
/// refers to and those it shows.
pub(super) trait Texts {
    fn texts(&mut self, each: &mut dyn FnMut(&mut String));
}

impl Texts for String {
    fn texts(&mut self, each: &mut dyn FnMut(&mut String)) {
        each(self);
    }
}

impl<T: Texts> Texts for Option<T> {
    fn texts(&mut self, each: &mut dyn FnMut(&mut String)) {
        if let Some(value) = self {
            value.texts(each);
        }
    }
}

impl<T: Texts> Texts for Vec<T> {
    fn texts(&mut self, each: &mut dyn FnMut(&mut String)) {
        for value in self {
            value.texts(each);
        }
    }
}

/// The words of one member, by the name each stands for.
struct Member<'a> {
    words: Vec<(&'a str, &'a str)>,
}

impl Member<'_> {
    /// `text` with the words of the member in it: `{w}` for the word of `w`, `{W}` for its
    /// Rust name. A name between braces the family does not know is an error.
    fn write(&self, text: &str) -> Result<String, String> {
        let mut out = text.to_string();
        for (name, word) in &self.words {
            out = out.replace(&format!("{{{name}}}"), word);
            out = out.replace(&format!("{{{}}}", pascal_case(name)), &pascal_case(word));
        }
        match (out.find('{'), out.find('}')) {
            (None, None) => Ok(out),
            _ => Err(format!(
                "\"{text}\": the family has no word in braces in \"{out}\""
            )),
        }
    }

    /// `def` with the words of the member in each of its texts.
    fn write_all<T: Texts + Clone>(&self, def: &T) -> Result<T, String> {
        let mut def = def.clone();
        let mut error = None;
        def.texts(&mut |text| match self.write(text) {
            Ok(written) => *text = written,
            Err(err) => {
                error.get_or_insert(err);
            }
        });
        error.map_or(Ok(def), Err)
    }
}

/// The blocks, the items and the recipes the files write out, the first two by their names and
/// their aliases: a family does not make those.
struct Written {
    /// Each name and alias, with the file that writes it out.
    blocks: HashMap<String, PathBuf>,
    items: HashMap<String, PathBuf>,
    /// The recipes, as `shape` reads them, with their counts and the file that writes them.
    recipes: HashMap<String, (u32, PathBuf)>,
}

/// What a recipe makes and from what, whatever its count and the letters its pattern is
/// written with: two recipes of the same shape are one.
fn shape(recipe: &RecipeDef) -> String {
    let cell = |c: char| {
        recipe
            .key
            .iter()
            .flatten()
            .find(|(letter, _)| *letter == c)
            .map_or_else(|| c.to_string(), |(_, item)| item.clone())
    };
    let pattern = recipe.pattern.as_ref().map(|rows| {
        rows.iter()
            .map(|row| row.chars().map(|c| (c != ' ').then(|| cell(c))).collect())
            .collect::<Vec<Vec<_>>>()
    });
    let mut shapeless = recipe.shapeless.clone();
    if let Some(items) = &mut shapeless {
        items.sort();
    }
    format!("{:?}", (&recipe.out, pattern, shapeless))
}

impl Written {
    fn of(files: &[(PathBuf, ContentFile)]) -> Self {
        let mut written = Self {
            blocks: HashMap::new(),
            items: HashMap::new(),
            recipes: HashMap::new(),
        };
        for (path, file) in files {
            let insert = |names: &mut HashMap<String, PathBuf>, name: &String| {
                names.insert(name.clone(), path.clone());
            };
            for recipe in &file.recipes {
                written
                    .recipes
                    .entry(shape(recipe))
                    .or_insert((recipe.count.unwrap_or(1), path.clone()));
            }
            for (name, def) in &file.blocks.0 {
                insert(&mut written.blocks, name);
                // the alias of a block also names its item
                for alias in def.aliases.iter().flatten() {
                    insert(&mut written.blocks, alias);
                    insert(&mut written.items, alias);
                }
            }
            for (name, def) in &file.items.0 {
                insert(&mut written.items, name);
                for alias in def.aliases.iter().flatten() {
                    insert(&mut written.items, alias);
                }
            }
        }
        written
    }
}

/// A block or an item a family would make for a member, that a file writes out instead: the
/// family's definition of it is dropped, which is to be told as a mistyped or a clashing name
/// replaces a whole definition silently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replaced {
    /// "block", "item" or "recipe" (of the same cells as the file's, with another count).
    pub kind: &'static str,
    pub name: String,
    /// The file of the family.
    pub family: PathBuf,
    /// The file that writes the member out, under that name or an alias of it.
    pub file: PathBuf,
}

impl fmt::Display for Replaced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = |path: &PathBuf| {
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned()
        };
        write!(
            f,
            "{} \"{}\" of a family in {} is replaced by the one {} writes out",
            self.kind,
            self.name,
            name(&self.family),
            name(&self.file)
        )
    }
}

/// Writes out the families of every file into the definitions of their files, in place, and
/// returns the members a file's own definition replaced.
pub(super) fn expand(files: &mut [(PathBuf, ContentFile)]) -> Result<Vec<Replaced>, ContentError> {
    let written = Written::of(files);
    let mut replaced = Vec::new();
    for (path, file) in files.iter_mut() {
        for (number, family) in std::mem::take(&mut file.families).into_iter().enumerate() {
            expand_family(family, file, path, &written, &mut replaced).map_err(|reason| {
                ContentError {
                    file: path.clone(),
                    reason: format!("family {}: {reason}", number + 1),
                }
            })?;
        }
    }
    Ok(replaced)
}

/// Writes `family` out into `file`, which is `path`, for each of its members.
fn expand_family(
    family: FamilyDef,
    file: &mut ContentFile,
    path: &Path,
    written: &Written,
    replaced: &mut Vec<Replaced>,
) -> Result<(), String> {
    let members = members(&family.each)?;
    let mut excepted: Vec<(&str, bool)> = family
        .except
        .iter()
        .map(|name| (name.as_str(), false))
        .collect();
    // whether the family makes nothing of `name`, which it would make
    let mut skip = |name: &str| {
        excepted
            .iter_mut()
            .find(|(except, _)| *except == name)
            .map(|(_, met)| *met = true)
            .is_some()
    };
    let mut tags: Vec<(String, TagDef)> = Vec::new();
    for member in &members {
        let words: Vec<&str> = member.words.iter().map(|(_, word)| *word).collect();
        let words = words.join(", ");
        let context = |what: String| {
            let words = &words;
            move |err: String| format!("member {words}: {what} {err}")
        };
        for (name, def) in &family.blocks.0 {
            let name = member.write(name).map_err(context("block".into()))?;
            let def = member
                .write_all(def)
                .map_err(context(format!("block \"{name}\":")))?;
            if skip(&name) {
                continue;
            }
            match written.blocks.get(&name) {
                Some(by) => replaced.push(Replaced {
                    kind: "block",
                    name,
                    family: path.to_path_buf(),
                    file: by.clone(),
                }),
                None => file.blocks.0.push((name, def)),
            }
        }
        for (name, def) in &family.items.0 {
            let name = member.write(name).map_err(context("item".into()))?;
            let def = member
                .write_all(def)
                .map_err(context(format!("item \"{name}\":")))?;
            if skip(&name) {
                continue;
            }
            match written.items.get(&name) {
                Some(by) => replaced.push(Replaced {
                    kind: "item",
                    name,
                    family: path.to_path_buf(),
                    file: by.clone(),
                }),
                None => file.items.0.push((name, def)),
            }
        }
        for (name, TagDef(members)) in &family.tags.0 {
            let name = member.write(name).map_err(context("tag".into()))?;
            let mut added = Vec::new();
            for item in members {
                let item = member
                    .write(item)
                    .map_err(context(format!("tag \"{name}\":")))?;
                if !skip(&item) {
                    added.push(item);
                }
            }
            match tags.iter_mut().find(|(known, _)| *known == name) {
                Some((_, TagDef(known))) => known.extend(added),
                None => tags.push((name, TagDef(added))),
            }
        }
        for def in &family.recipes {
            let recipe = member.write_all(def).map_err(context("recipe".into()))?;
            if skip(&recipe.out) {
                continue;
            }
            // a recipe a file writes out with the same cells is the file's, kept where it is
            match written.recipes.get(&shape(&recipe)) {
                Some((count, by)) => {
                    if *count != recipe.count.unwrap_or(1) {
                        replaced.push(Replaced {
                            kind: "recipe",
                            name: recipe.out,
                            family: path.to_path_buf(),
                            file: by.clone(),
                        });
                    }
                }
                None => file.recipes.push(recipe),
            }
        }
        for (input, output) in &family.smelting {
            let input = member.write(input).map_err(context("smelting".into()))?;
            let output = member.write(output).map_err(context("smelting".into()))?;
            if !skip(&input) {
                file.smelting.push((input, output));
            }
        }
        for (name, FuelDef(ticks)) in &family.fuel.0 {
            let name = member.write(name).map_err(context("fuel".into()))?;
            if !skip(&name) {
                file.fuel.0.push((name, FuelDef(*ticks)));
            }
        }
    }
    if let Some((name, _)) = excepted.iter().find(|(_, met)| !met) {
        return Err(format!("except: the family makes nothing named \"{name}\""));
    }
    file.tags.0.extend(tags);
    Ok(())
}

/// The members of a family of `each`: the words of each list side by side.
fn members(each: &BTreeMap<String, Vec<String>>) -> Result<Vec<Member<'_>>, String> {
    let Some(count) = each.values().next().map(Vec::len) else {
        return Err("each: a family has one list of words at least".to_string());
    };
    for (name, words) in each {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase()) {
            return Err(format!(
                "each: \"{name}\" is not a name of lowercase letters, as w"
            ));
        }
        if words.len() != count {
            return Err(format!(
                "each: the lists do not all have {count} words, as the first"
            ));
        }
    }
    if count == 0 {
        return Err("each: a family has one member at least".to_string());
    }
    Ok((0..count)
        .map(|index| Member {
            words: each
                .iter()
                .map(|(name, words)| (name.as_str(), words[index].as_str()))
                .collect(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use crate::content::files::tests::game_folder_with;
    use crate::content::{Content, ContentError};
    use crate::world::{BlockId, Form, Ingredient, ItemCategory, ItemId, ItemType};

    fn load(text: &str) -> Result<Content, ContentError> {
        Content::load(game_folder_with(text).path())
    }

    /// The ticks `item` burns in a furnace with `content`.
    fn fuel_ticks_in(content: &Content, item: ItemId) -> Option<u16> {
        content
            .crafting
            .fuels
            .iter()
            .find(|(fuel, _)| *fuel == item)
            .map(|&(_, ticks)| ticks)
    }

    #[test]
    fn a_family_is_what_its_file_would_be_with_each_member_written_out() {
        let family = load(
            r#"(families: [(
                each: {"g": ["amber", "jade"], "o": ["sand", "gravel"]},
                blocks: {
                    "{g}_brick": (hardness: 4.0, tools: [Pickaxe], faces: (all: "{G}Brick")),
                    "{g}_tile": (like: "{g}_brick", drops: [(1, "{o}", 2)]),
                },
                items: {"{g}_brick": (category: Nature, name: (en: "{G} brick"))},
                tags: {"gem_bricks": ["{g}_brick"]},
                recipes: [(out: "{g}_tile", count: 2, pattern: ["B"], key: {'B': "{g}_brick"})],
                smelting: [("{g}_brick", "{o}")],
                fuel: {"{g}_tile": 50},
            )])"#,
        )
        .unwrap();
        let written = load(
            r#"(
                blocks: {
                    "amber_brick": (hardness: 4.0, tools: [Pickaxe], faces: (all: "AmberBrick")),
                    "amber_tile": (hardness: 4.0, tools: [Pickaxe], faces: (all: "AmberBrick"),
                                   drops: [(1, "sand", 2)]),
                    "jade_brick": (hardness: 4.0, tools: [Pickaxe], faces: (all: "JadeBrick")),
                    "jade_tile": (hardness: 4.0, tools: [Pickaxe], faces: (all: "JadeBrick"),
                                  drops: [(1, "gravel", 2)]),
                },
                items: {
                    "amber_brick": (category: Nature, name: (en: "Amber brick")),
                    "jade_brick": (category: Nature, name: (en: "Jade brick")),
                },
                tags: {"gem_bricks": ["amber_brick", "jade_brick"]},
                recipes: [
                    (out: "amber_tile", count: 2, pattern: ["B"], key: {'B': "amber_brick"}),
                    (out: "jade_tile", count: 2, pattern: ["B"], key: {'B': "jade_brick"}),
                ],
                smelting: [("amber_brick", "sand"), ("jade_brick", "gravel")],
                fuel: {"amber_tile": 50, "jade_tile": 50},
            )"#,
        )
        .unwrap();
        assert!(family.same_properties(&written));
        let tile = family.block_named("jade_tile").unwrap();
        assert_eq!(family.block(tile).hardness, Some(400));
        let brick = family.item_named("jade_brick").unwrap();
        assert_eq!(family.item(brick).category, ItemCategory::Nature);
        let tile = family.item_named("jade_tile").unwrap();
        assert_eq!(fuel_ticks_in(&family, tile), Some(50));
    }

    #[test]
    fn a_member_has_none_of_what_is_excepted_and_its_own_of_what_a_file_writes_out() {
        let content = load(
            r#"(
                blocks: {
                    "jade_brick": (hardness: 9.0),
                    "amber": (hardness: 2.0, aliases: ["amber_brick"]),
                },
                families: [(
                    each: {"g": ["amber", "jade", "onyx"]},
                    except: ["onyx_brick"],
                    blocks: {"{g}_brick": (hardness: 4.0)},
                    recipes: [(out: "{g}_brick", pattern: ["D"], key: {'D': "dirt"})],
                    fuel: {"{g}_brick": 50},
                )],
            )"#,
        )
        .unwrap();
        // the onyx has no brick, and no recipe of one
        assert_eq!(content.block_named("onyx_brick"), None);
        assert_eq!(content.item_named("onyx_brick"), None);
        // the jade's is the one written out, which the family's recipe makes
        let jade = content.block_named("jade_brick").unwrap();
        assert_eq!(content.block(jade).hardness, Some(900));
        // the amber's is the amber, which the alias names, and which it makes too
        let amber = content.block_named("amber").unwrap();
        assert_eq!(content.block_named("amber_brick"), Some(amber));
        let amber_item = content.item_named("amber").unwrap();
        assert_eq!(content.item_named("amber_brick"), Some(amber_item));
        assert_eq!(
            content.item(amber_item).default_type,
            ItemType::Block(amber)
        );
        assert_eq!(content.block_aliases["amber_brick"], amber);
        let dirt = Some(Ingredient::Item(ItemId::Dirt));
        let made: Vec<_> = content
            .crafting
            .recipes
            .iter()
            .filter(|recipe| recipe.cells == [dirt])
            .map(|recipe| recipe.output)
            .collect();
        assert_eq!(
            made,
            [amber_item, content.item_named("jade_brick").unwrap()]
        );
        assert_eq!(fuel_ticks_in(&content, amber_item), Some(50));
        // an alias is no block of its own
        assert!(!content.block_names.contains(&"amber_brick".to_string()));
    }

    #[test]
    fn a_member_a_file_writes_out_instead_is_told() {
        let folder = game_folder_with(
            r#"(
                blocks: {
                    "jade_brick": (hardness: 9.0),
                    "amber": (hardness: 2.0, aliases: ["amber_brick"]),
                },
                items: {"jade_tile": (category: Nature)},
                families: [(
                    each: {"g": ["amber", "jade", "onyx"]},
                    blocks: {"{g}_brick": (hardness: 4.0)},
                    items: {"{g}_tile": ()},
                )],
            )"#,
        );
        let (_, _, replaced) = Content::load_telling(folder.path(), None).unwrap();
        let told: Vec<String> = replaced
            .iter()
            .map(ToString::to_string)
            .filter(|told| told.contains("family in extra.ron"))
            .collect();
        assert_eq!(
            told,
            [
                "block \"amber_brick\" of a family in extra.ron is replaced by the one extra.ron writes out",
                "block \"jade_brick\" of a family in extra.ron is replaced by the one extra.ron writes out",
                "item \"jade_tile\" of a family in extra.ron is replaced by the one extra.ron writes out",
            ]
        );
        // the oak's pieces the palette writes out are told too, and nothing of the other woods
        assert!(replaced.iter().any(|r| r.name == "oak_slab"));
        assert!(!replaced.iter().any(|r| r.name.contains("spruce")));
    }

    #[test]
    fn a_recipe_a_file_writes_out_with_the_same_cells_is_the_files_and_told_if_the_count_differs() {
        let folder = game_folder_with(
            r#"(
                recipes: [
                    (out: "amber_brick", count: 2, pattern: ["A"], key: {'A': "dirt"}),
                    (out: "jade_brick", count: 4, pattern: ["J"], key: {'J': "dirt"}),
                ],
                families: [(
                    each: {"g": ["amber", "jade"]},
                    items: {"{g}_brick": ()},
                    recipes: [(out: "{g}_brick", count: 4, pattern: ["D"], key: {'D': "dirt"})],
                )],
            )"#,
        );
        let (content, _, replaced) = Content::load_telling(folder.path(), None).unwrap();
        let told: Vec<String> = replaced
            .iter()
            .map(ToString::to_string)
            .filter(|told| told.starts_with("recipe"))
            .collect();
        // only the amber's count differs from the family's
        assert_eq!(
            told,
            ["recipe \"amber_brick\" of a family in extra.ron is replaced by the one extra.ron writes out"]
        );
        let dirt = Some(Ingredient::Item(ItemId::Dirt));
        let made: Vec<_> = content
            .crafting
            .recipes
            .iter()
            .filter(|recipe| recipe.cells == [dirt])
            .map(|recipe| (recipe.output, recipe.nb))
            .collect();
        let item = |name| content.item_named(name).unwrap();
        assert_eq!(made, [(item("amber_brick"), 2), (item("jade_brick"), 4)]);
    }

    #[test]
    fn a_bad_family_like_or_alias_is_refused_with_its_file_and_what_is_wrong() {
        let cases = [
            (
                r#"(families: [(each: {"g": ["a"], "h": ["b", "c"]})])"#,
                "family 1: each: the lists do not all have 1 words",
            ),
            (
                r#"(families: [(each: {})])"#,
                "family 1: each: a family has one",
            ),
            (r#"(families: [(each: {"g": []})])"#, "one member at least"),
            (
                r#"(families: [(each: {"G": ["amber"]})])"#,
                "\"G\" is not a name of lowercase letters",
            ),
            (
                r#"(families: [(each: {"g": ["amber"]}, blocks: {"{x}_brick": ()})])"#,
                "family 1: member amber: block \"{x}_brick\": the family has no word",
            ),
            (
                r#"(families: [(each: {"g": ["amber"]}, blocks: {"{g}_brick": (faces: (all: "{Gx}"))})])"#,
                "member amber: block \"amber_brick\": \"{Gx}\"",
            ),
            (
                r#"(families: [(each: {"g": ["amber"]}, except: ["amber_tile"], blocks: {"{g}_brick": ()})])"#,
                "except: the family makes nothing named \"amber_tile\"",
            ),
            (
                r#"(blocks: {"amber": (like: "ambre")})"#,
                "block \"amber\": like: no block is named \"ambre\"",
            ),
            (
                r#"(blocks: {"amber": (like: "jade"), "jade": (like: "amber")})"#,
                "like: amber is like jade is like amber again",
            ),
            (
                r#"(blocks: {"amber": (aliases: ["stone"])})"#,
                "block \"amber\": aliases: \"stone\" already names a block",
            ),
            (
                r#"(blocks: {"amber": (aliases: ["Amber"])})"#,
                "aliases: \"Amber\" is not words in lowercase",
            ),
            (
                r#"(items: {"apple": (aliases: ["stick"])})"#,
                "item \"apple\": aliases: \"stick\" already names an item",
            ),
        ];
        for (text, expected) in cases {
            let error = load(text).unwrap_err();
            assert_eq!(error.file.file_name().unwrap(), "extra.ron", "{text}");
            assert!(error.to_string().contains(expected), "{text}: {error}");
        }
    }

    #[test]
    fn a_new_wood_is_a_word_in_the_list_of_the_woods() {
        let folder = game_folder_with("()");
        let palette = folder.path().join("palette.ron");
        // the list of the woods, whichever they are: cherry goes after the last of them
        let list = r#"each: {"w": ["#;
        let text = std::fs::read_to_string(&palette).unwrap();
        assert_eq!(text.matches(list).count(), 1);
        let start = text.find(list).unwrap() + list.len();
        let end = start + text[start..].find(']').unwrap();
        let last = text[start..end]
            .rsplit(", ")
            .next()
            .unwrap()
            .trim_matches('"');
        let text = format!("{}, \"cherry\"{}", &text[..end], &text[end..]);
        std::fs::write(&palette, text).unwrap();
        let game = Content::load(&crate::content::files::tests::game_folder()).unwrap();
        let content = Content::load(folder.path()).unwrap();

        // every block and every item of the engine keeps its number; those the files add are
        // numbered by name, the woods' among them, and all are still there
        let engine = BlockId::ENGINE.len();
        assert_eq!(content.block_names[..engine], game.block_names[..engine]);
        let items = ItemId::ENGINE.len();
        assert_eq!(content.item_names[..items], game.item_names[..items]);
        for name in &game.block_names {
            assert!(content.block_names.contains(name), "{name}");
        }
        for name in &game.item_names {
            assert!(content.item_names.contains(name), "{name}");
        }
        let block = |name: &str| {
            let id = content
                .block_named(name)
                .unwrap_or_else(|| panic!("{name}"));
            (id, content.block(id))
        };
        let item = |name: &str| content.item_named(name).unwrap_or_else(|| panic!("{name}"));
        // its log and planks, which break as the others
        let (planks, planks_props) = block("cherry_planks");
        assert_eq!(planks_props.hardness, Some(200));
        assert_eq!(
            content.item(item("cherry_planks")).category,
            ItemCategory::Wood
        );
        assert_eq!(block("cherry_log").1.look.faces[0], "CherryLogTop");
        // its slab, stairs, door, trapdoor and gate, made of the planks, shown with its textures
        for (name, form) in [
            ("cherry_slab", Form::Slab),
            ("cherry_stairs", Form::Stairs),
            ("cherry_trapdoor", Form::Trapdoor { open: false }),
            ("cherry_fence_gate", Form::FenceGate { open: false }),
        ] {
            let palette = block(name).1.palette.unwrap();
            assert_eq!((palette.form, palette.base), (form, planks), "{name}");
            assert_eq!(palette.item, item(name));
        }
        assert_eq!(block("cherry_slab").1.look.faces[0], "CherryPlanks");
        let (door, door_props) = block("cherry_door");
        assert_eq!(door_props.look.faces[0], "CherryDoor");
        assert_eq!(door_props.door_top, Some(block("cherry_door_top").0));
        assert_eq!(door_props.toggled, Some(block("open_cherry_door").0));
        assert_eq!(block("open_cherry_door").1.toggled, Some(door));
        assert_eq!(
            block("open_cherry_door_top").1.look.faces[0],
            "CherryDoorTop"
        );
        assert_eq!(
            block("open_cherry_trapdoor").1.look.faces[0],
            "CherryTrapdoor"
        );
        assert_eq!(
            content.item(item("cherry_door")).default_type,
            ItemType::Block(door)
        );
        // its recipes, after those of the last wood: the planks from the log, then the others
        let made: Vec<(ItemId, u32)> = content
            .crafting
            .recipes
            .iter()
            .filter(|recipe| {
                recipe
                    .cells
                    .contains(&Some(Ingredient::Item(item("cherry_planks"))))
            })
            .map(|recipe| (recipe.output, recipe.nb))
            .collect();
        assert_eq!(
            made,
            [
                (item("cherry_slab"), 6),
                (item("cherry_stairs"), 4),
                (item("cherry_door"), 1),
                (item("cherry_trapdoor"), 2),
                (item("cherry_fence_gate"), 1),
            ]
        );
        let last_gate = game.item_named(&format!("{last}_fence_gate")).unwrap();
        let last_gate = game
            .crafting
            .recipes
            .iter()
            .position(|recipe| recipe.output == last_gate)
            .unwrap();
        assert_eq!(
            content.crafting.recipes[last_gate + 1].output,
            item("cherry_planks")
        );
        assert_eq!(
            content.crafting.recipes[last_gate + 2].output,
            item("cherry_slab")
        );
        // the planks recipe is made once for each wood, the oak's where `crafting.ron` has it
        let planks_made = |planks: &str| {
            let log = Some(Ingredient::Item(item(&planks.replace("planks", "log"))));
            content
                .crafting
                .recipes
                .iter()
                .filter(|recipe| recipe.output == item(planks) && recipe.cells == [log])
                .map(|recipe| recipe.nb)
                .collect::<Vec<_>>()
        };
        assert_eq!(planks_made("cherry_planks"), [4]);
        assert_eq!(planks_made("oak_planks"), [4]);
        // its planks are planks, and it burns and smelts as the others
        let planks_tag = &content.crafting.tags[crate::world::ItemTag::Planks.index()];
        assert_eq!(planks_tag.members.last(), Some(&item("cherry_planks")));
        assert_eq!(fuel_ticks_in(&content, item("cherry_slab")), Some(150));
        assert_eq!(fuel_ticks_in(&content, item("cherry_log")), Some(300));
        assert!(content
            .crafting
            .smelting
            .contains(&(item("cherry_log"), ItemId::Charcoal)));
    }
}
