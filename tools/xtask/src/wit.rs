//! `docs/reference/modapi.md`, generated from `crates/modapi/wit/modapi.wit`: its interfaces and
//! worlds, each item with its doc comment and its definition.

use std::{fs, path::Path};

/// The WIT of the mod API, from the root of the repository.
pub const WIT: &str = "crates/modapi/wit/modapi.wit";

/// An item of an interface or a world: a function, a type, an import or an export.
#[derive(Debug, PartialEq)]
pub struct Item {
    pub doc: String,
    /// Its definition as written, its inner doc comments included, without its own indent.
    pub definition: String,
}

/// An interface or a world.
#[derive(Debug, PartialEq)]
pub struct Block {
    /// `interface` or `world`.
    pub kind: String,
    pub name: String,
    pub doc: String,
    pub items: Vec<Item>,
}

/// The package line (`rustcraft:modapi@0.3.0`) and the interfaces and worlds of `wit`.
pub fn parse(wit: &str) -> Result<(String, Vec<Block>), String> {
    let mut package = None;
    let mut blocks = Vec::new();
    let mut docs: Vec<String> = Vec::new();
    let mut lines = wit.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix("package ") {
            package = Some(name.trim_end_matches(';').to_string());
        } else if let Some(doc) = trimmed.strip_prefix("///") {
            docs.push(doc.trim().to_string());
        } else if let Some((kind, rest)) = trimmed.split_once(' ') {
            if (kind == "interface" || kind == "world") && trimmed.ends_with('{') {
                let name = rest.trim_end_matches('{').trim().trim_start_matches('%');
                let mut block = Block {
                    kind: kind.to_string(),
                    name: name.to_string(),
                    doc: docs.join(" "),
                    items: Vec::new(),
                };
                docs.clear();
                block.items = items(&mut lines).map_err(|err| format!("{kind} {name}: {err}"))?;
                blocks.push(block);
            } else if !trimmed.starts_with("//") {
                docs.clear();
            }
        }
    }
    Ok((package.ok_or("no package line")?, blocks))
}

/// The items of a block, read up to the `}` that closes it.
fn items<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    let mut docs: Vec<String> = Vec::new();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed == "}" {
            return Ok(items);
        }
        if let Some(doc) = trimmed.strip_prefix("///") {
            docs.push(doc.trim().to_string());
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") {
            docs.clear();
            continue;
        }
        // the item runs until its braces close and it ends with `;` or `}`
        let indent = line.len() - line.trim_start().len();
        let mut definition = vec![trimmed.to_string()];
        let mut depth = braces(trimmed);
        while depth > 0 || !(ends_item(definition.last().unwrap())) {
            let next = lines.next().ok_or("an item does not end")?;
            depth += braces(next.trim());
            let cut = next.len() - next.trim_start().len();
            definition.push(next[cut.min(indent)..].trim_end().to_string());
        }
        items.push(Item {
            doc: docs.join(" "),
            definition: definition.join("\n"),
        });
        docs.clear();
    }
    Err("the block does not end".to_string())
}

fn ends_item(line: &str) -> bool {
    let line = line.trim();
    line.ends_with(';') || line.ends_with('}')
}

fn braces(line: &str) -> i32 {
    if line.starts_with("//") {
        return 0;
    }
    line.matches('{').count() as i32 - line.matches('}').count() as i32
}

/// The name of an item, for the index: `block` for `block: func(...)`, `region` for `record
/// region {...}`, `log` for `import log;`.
fn name_of(definition: &str) -> String {
    let first = definition.lines().next().unwrap_or_default();
    let words: Vec<&str> = first
        .split(|c: char| c.is_whitespace() || c == ':' || c == '{' || c == ';' || c == '=')
        .filter(|word| !word.is_empty())
        .collect();
    let word = match words.as_slice() {
        ["import" | "export", name, ..] => name,
        ["record" | "enum" | "variant" | "flags" | "type" | "resource", name, ..] => name,
        [name, ..] => name,
        [] => "",
    };
    word.trim_start_matches('%').to_string()
}

/// The first sentence of `text`, for the index: up to its first `. `.
fn first_sentence(text: &str) -> &str {
    match text.find(". ") {
        Some(end) => &text[..=end],
        None => text,
    }
}

/// The page, from the root of the repository.
pub fn page(root: &Path) -> Result<String, String> {
    let path = root.join(WIT);
    let wit = fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    let (package, blocks) = parse(&wit).map_err(|err| format!("{WIT}: {err}"))?;
    let mut page = format!(
        "# Mod API\n\
         \n\
         <!-- Generated by `cargo xtask docs` from {WIT}: do not edit. -->\n\
         \n\
         The interface between the server and the mods of the packs, package `{package}`. A mod\n\
         is a WebAssembly component built for `wasm32-wasip2` against one of the worlds below:\n\
         it calls the functions of the interfaces it imports and implements those it exports.\n\
         How to write one: [MODS.md](../MODS.md). The Rust side of a mod uses the bindings of\n\
         `crates/modapi`.\n\
         \n\
         | Interface or world | Items | What it is |\n\
         |--------------------|-------|------------|\n"
    );
    for block in &blocks {
        page.push_str(&format!(
            "| [`{}`](#{}-{}) | {} | {} |\n",
            block.name,
            block.kind,
            block.name,
            block.items.len(),
            first_sentence(&block.doc).replace('|', "\\|")
        ));
    }
    for block in &blocks {
        page.push_str(&format!("\n## {} {}\n", block.kind, block.name));
        if !block.doc.is_empty() {
            page.push_str(&format!("\n{}\n", block.doc));
        }
        page.push('\n');
        for item in &block.items {
            let one_line = !item.definition.contains('\n');
            if item.doc.is_empty() && one_line {
                page.push_str(&format!("- `{}`\n", item.definition));
                continue;
            }
            if one_line {
                page.push_str(&format!("- `{}` — {}\n", item.definition, item.doc));
                continue;
            }
            page.push_str(&format!("- **`{}`**", name_of(&item.definition)));
            if !item.doc.is_empty() {
                page.push_str(&format!(" — {}", item.doc));
            }
            page.push_str("\n\n  ```wit\n");
            for line in item.definition.lines() {
                match line.is_empty() {
                    true => page.push('\n'),
                    false => page.push_str(&format!("  {line}\n")),
                }
            }
            page.push_str("  ```\n\n");
        }
    }
    // a list ended by a code block leaves a blank line before the next title
    while page.ends_with("\n\n") {
        page.pop();
    }
    Ok(page.replace("\n\n\n", "\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIT_TEXT: &str = "package rustcraft:test@1.0.0;

/// The types.
interface types {
  /// A position.
  record pos { x: s32, y: s32 }
  type id = u64;
}

/// The world
/// of the mods.
interface %world {
  use types.{pos};

  /// Places a block.
  place: func(at: pos) -> bool;
  /// What a mob does.
  variant intent {
    /// Nothing.
    keep,
    walk-to(pos),
  }
}

world gameplay {
  import %world;
  /// Called once.
  export init: func();
}
";

    #[test]
    fn every_interface_and_world_is_read_with_its_items_and_their_doc() {
        let (package, blocks) = parse(WIT_TEXT).unwrap();
        assert_eq!(package, "rustcraft:test@1.0.0");
        let names: Vec<(&str, &str)> = blocks
            .iter()
            .map(|block| (block.kind.as_str(), block.name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("interface", "types"),
                ("interface", "world"),
                ("world", "gameplay")
            ]
        );
        assert_eq!(blocks[1].doc, "The world of the mods.");
        let world = &blocks[1].items;
        assert_eq!(world.len(), 3, "{world:?}");
        assert_eq!(world[1].doc, "Places a block.");
        assert_eq!(world[1].definition, "place: func(at: pos) -> bool;");
    }

    #[test]
    fn an_item_over_several_lines_keeps_its_lines_and_its_inner_docs() {
        let (_, blocks) = parse(WIT_TEXT).unwrap();
        let intent = &blocks[1].items[2];
        assert_eq!(intent.doc, "What a mob does.");
        assert_eq!(
            intent.definition,
            "variant intent {\n  /// Nothing.\n  keep,\n  walk-to(pos),\n}"
        );
        assert_eq!(name_of(&intent.definition), "intent");
    }

    #[test]
    fn the_index_takes_the_first_sentence_of_a_doc() {
        assert_eq!(first_sentence("The bots. A bot is a player."), "The bots.");
        assert_eq!(
            first_sentence("The log of the server."),
            "The log of the server."
        );
    }

    #[test]
    fn a_comment_between_two_items_is_not_the_doc_of_the_second() {
        let (_, blocks) = parse(
            "package a:b;\ninterface i {\n  /// lost\n\n  f: func();\n  // note\n  g: func();\n}\n",
        )
        .unwrap();
        assert_eq!(blocks[0].items[0].doc, "");
        assert_eq!(blocks[0].items[1].doc, "");
    }
}
