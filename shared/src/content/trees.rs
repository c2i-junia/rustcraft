//! The shapes of trees of the content files (`TreeShape`), by key
//! (`docs/reference/content-format.md`, Trees), which the biomes of the Atlas set grow by name
//! (`trees: [(Shape("spruce"), 0.02)]`):
//!
//! ```ron
//! (
//!     trees: {
//!         "spruce": (
//!             log: "spruce_log",
//!             leaves: "spruce_leaves",
//!             trunk: (6, 9),
//!             crown: Layers(radius: 2, height: 7),
//!         ),
//!     },
//! )
//! ```
//!
//! A key is written bare for a shape of the base game (`spruce` is `rustcraft:spruce`) and after
//! its namespace for one of a pack. A shape is defined once in the files of a folder; a pack that
//! defines a shape of a folder read before it replaces that whole definition.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::files::{content_name_flaw, Kind, Named, Names};
use super::ContentError;
use crate::world::{Branches, Crown, TreeShape, BASE_NAMESPACE};

/// A shape of tree in a file: a straight trunk one log wide, without branches, by default.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct TreeFileDef {
    pub log: String,
    pub leaves: String,
    /// `(fewest, most)` logs.
    pub trunk: (i32, i32),
    #[serde(default)]
    pub wide: bool,
    #[serde(default)]
    pub lean: i32,
    #[serde(default)]
    pub branches: BranchesDef,
    pub crown: Crown,
}

impl Kind for TreeFileDef {
    const KIND: &'static str = "tree";
}

/// `Branches`: none by default.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields, default)]
pub(super) struct BranchesDef {
    pub count: (i32, i32),
    pub length: (i32, i32),
    pub height: (i32, i32),
    pub tip: i32,
}

impl Default for BranchesDef {
    fn default() -> Self {
        Self {
            count: (0, 0),
            length: (1, 1),
            height: (0, 0),
            tip: 0,
        }
    }
}

/// The key of the shape or the biome a file names `name`: `rustcraft:spruce` for `spruce`.
pub(super) fn key_of(name: &str) -> String {
    if name.contains(':') {
        name.to_string()
    } else {
        format!("{BASE_NAMESPACE}{name}")
    }
}

impl TreeFileDef {
    fn build(self, key: String, names: &Names) -> Result<TreeShape, String> {
        let shape = TreeShape {
            key,
            log: names.block("log", &self.log)?,
            leaves: names.block("leaves", &self.leaves)?,
            trunk: self.trunk,
            wide: self.wide,
            lean: self.lean,
            branches: Branches {
                count: self.branches.count,
                length: self.branches.length,
                height: self.branches.height,
                tip: self.branches.tip,
            },
            crown: self.crown,
        };
        match shape.flaw() {
            Some(flaw) => Err(flaw),
            None => Ok(shape),
        }
    }
}

/// The shapes of `files`, the definitions of each file by its path, read in this order, the
/// files of `folder` being the base game's: those of the base game in the order of its files,
/// then the others by key.
pub(super) fn build(
    files: Vec<(&Path, Named<TreeFileDef>)>,
    folder: &Path,
    names: &Names,
) -> Result<Vec<TreeShape>, ContentError> {
    let fail = |file: &Path, reason: String| ContentError {
        file: file.to_path_buf(),
        reason,
    };
    let mut shapes: Vec<(TreeShape, PathBuf, bool)> = Vec::new();
    for (file, defs) in files {
        for (name, def) in defs.0 {
            if let Some(flaw) = content_name_flaw("tree", &name) {
                return Err(fail(file, flaw));
            }
            let key = key_of(&name);
            let shape = def
                .build(key.clone(), names)
                .map_err(|reason| fail(file, format!("tree \"{name}\": {reason}")))?;
            match shapes.iter_mut().find(|(other, ..)| other.key == key) {
                Some((_, other, _)) if other.parent() == file.parent() => {
                    return Err(fail(
                        file,
                        format!("tree \"{name}\" is also defined in {}", other.display()),
                    ));
                }
                // a pack changes a shape of a folder read before it
                Some(found) => *found = (shape, file.to_path_buf(), found.2),
                None => shapes.push((shape, file.to_path_buf(), file.parent() == Some(folder))),
            }
        }
    }
    shapes.sort_by(|(a, _, base_a), (b, _, base_b)| match (base_a, base_b) {
        (true, true) => std::cmp::Ordering::Equal,
        _ => base_b.cmp(base_a).then_with(|| a.key.cmp(&b.key)),
    });
    Ok(shapes.into_iter().map(|(shape, ..)| shape).collect())
}

#[cfg(test)]
mod tests {
    use super::super::files::tests::{content_with_packs, game_folder, game_folder_with};
    use super::super::Content;
    use crate::world::tree::{TREE_HEIGHT, TREE_REACH};
    use crate::world::Tree;

    /// A shape of a file, `fields` added to its blocks.
    fn tree(key: &str, fields: &str) -> String {
        format!(r#"(trees: {{"{key}": (log: "oak_log", leaves: "oak_leaves", {fields})}})"#)
    }

    #[test]
    fn every_tree_of_the_content_fits_the_bounds_of_the_structures() {
        let content = Content::load(&game_folder()).unwrap();
        assert!(!content.trees.is_empty());
        for shape in &content.trees {
            assert_eq!(shape.flaw(), None, "{}", shape.key);
            assert!(shape.reach() <= TREE_REACH, "{}", shape.key);
            assert!(shape.height() <= TREE_HEIGHT, "{}", shape.key);
            assert!(
                !content.block_origin(shape.log).is_empty()
                    && !content.block_origin(shape.leaves).is_empty(),
                "{}",
                shape.key
            );
        }
        // and so does every shape a biome grows
        for def in &content.biomes {
            for (tree, _) in &def.flora.trees {
                if let Tree::Shape(shape) = tree {
                    assert_eq!(shape.flaw(), None, "{}: {}", def.key, shape.key);
                }
            }
        }
    }

    #[test]
    fn a_bad_tree_is_refused_with_its_file_and_its_entry() {
        let cases = [
            (
                r#"(trees: {"stump": (log: "oak_lgo", leaves: "oak_leaves", trunk: (1, 2), crown: Blob(radius: 1, height: 2))})"#.to_string(),
                r#"tree "stump": log: no block is named "oak_lgo""#,
            ),
            (
                tree("stump", "trunk: (3, 2), crown: Blob(radius: 1, height: 2)"),
                r#"tree "stump": trunk: (3, 2)"#,
            ),
            (
                tree("stump", "trunk: (3, 4), crown: Blob(radius: 9, height: 2)"),
                r#"tree "stump": its largest tree reaches"#,
            ),
            (
                tree("stump", "trunk: (3, 40), crown: Blob(radius: 1, height: 2)"),
                r#"tree "stump": its tallest tree stands"#,
            ),
            (
                tree(
                    "stump",
                    "trunk: (3, 4), crown: Blob(radius: 1, height: 2), branches: (count: (1, 2), length: (2, 9))",
                ),
                r#"tree "stump": its largest tree reaches"#,
            ),
            (
                tree("stump", "trunk: (3, 4), crown: Palm(fronds: 12, length: 2)"),
                r#"tree "stump": crown: fronds"#,
            ),
            (
                tree("stump", "trunk: (3, 4), crown: Cone(radius: 1)"),
                r#"tree "stump""#,
            ),
            (
                tree("rustcraft:stump", "trunk: (3, 4), crown: Blob(radius: 1, height: 2)"),
                r#"tree "rustcraft:stump": a name of the base game is written bare"#,
            ),
            (
                r#"(biomes: {"badlands": (name: "Test", flora: (trees: [(Shape("nowhere"), 0.1)]))})"#.to_string(),
                r#"biome "badlands": flora: trees: no tree is named "rustcraft:nowhere""#,
            ),
        ];
        for (file, reason) in cases {
            let folder = game_folder_with(&file);
            let error = Content::load(folder.path()).unwrap_err();
            assert_eq!(error.file.file_name().unwrap(), "extra.ron", "{error}");
            assert!(error.reason.contains(reason), "{error}\nexpected: {reason}");
        }
    }

    #[test]
    fn a_biome_grows_a_shape_of_the_content_by_its_key() {
        let file = r#"(
            trees: {"test_pine": (log: "spruce_log", leaves: "spruce_leaves", trunk: (5, 7), crown: Layers(radius: 2, height: 5))},
            biomes: {"test_pinewood": (name: "Test", flora: (trees: [(Shape("test_pine"), 0.1), (Oak, 0.01)]))},
        )"#;
        let folder = game_folder_with(file);
        let content = Content::load(folder.path()).unwrap();
        let shape = content
            .trees
            .iter()
            .find(|shape| shape.key == "rustcraft:test_pine")
            .unwrap();
        let pinewood = content
            .biomes
            .iter()
            .find(|def| def.key == "rustcraft:test_pinewood")
            .unwrap();
        assert_eq!(
            pinewood.flora.trees[0].0,
            Tree::Shape(Box::new(shape.clone()))
        );
        assert_eq!(pinewood.flora.trees[1].0, Tree::Oak);
    }

    #[test]
    fn a_pack_changes_a_tree_of_the_base_game_and_its_biomes_grow_the_new_one() {
        let game = Content::load(&game_folder()).unwrap();
        let first = &game.trees[0];
        let name = first.key.strip_prefix("rustcraft:").unwrap();
        let file = format!(
            r#"(
                trees: {{"{name}": (log: "oak_log", leaves: "oak_leaves", trunk: (2, 3), crown: Blob(radius: 1, height: 2))}},
                biomes: {{"mypack:grove": (name: "Grove", flora: (trees: [(Shape("{name}"), 0.1)]))}},
            )"#
        );
        let (_content, base) = content_with_packs(&[("mypack", "trees.ron", &file)]);
        let (content, ..) = Content::load_packs(&base, None).unwrap();
        assert_eq!(content.trees[0].key, first.key);
        assert_eq!(content.trees[0].trunk, (2, 3));
        let grove = content
            .biomes
            .iter()
            .find(|def| def.key == "mypack:grove")
            .unwrap();
        assert_eq!(
            grove.flora.trees[0].0,
            Tree::Shape(Box::new(content.trees[0].clone()))
        );
    }
}
