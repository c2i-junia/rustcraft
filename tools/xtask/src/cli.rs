//! `docs/reference/cli.md`, generated from the `Args` structs of the game and of the server: the
//! text of their clap attributes and doc comments, read as text so that xtask does not build
//! the game (Bevy) to print it.

use std::{fs, path::Path};

/// An executable whose options the page lists.
pub struct Program {
    /// The title of its section.
    pub title: &'static str,
    /// The name it is installed under.
    pub command: &'static str,
    /// The file of its `Args`, from the root of the repository.
    pub source: &'static str,
}

pub const PROGRAMS: [Program; 2] = [
    Program {
        title: "The game",
        command: "rustcraft",
        source: "client/src/lib.rs",
    },
    Program {
        title: "The server",
        command: "rustcraft-server",
        source: "server/src/main.rs",
    },
];

/// The folders whose `const NAME: T = value;` give the defaults their value.
const CONSTANT_FOLDERS: [&str; 5] = [
    "crates/protocol/src",
    "crates/rc_core/src",
    "shared/src",
    "server/src",
    "client/src",
];

/// An option of a command line.
#[derive(Debug, Default, PartialEq)]
pub struct Opt {
    pub field: String,
    pub short: Option<char>,
    pub long: String,
    /// `None` for a switch.
    pub value: Option<String>,
    /// The value may be left out (`num_args = 0..=1`).
    pub value_optional: bool,
    /// The option may be given several times.
    pub repeated: bool,
    pub default: Option<String>,
    /// The values a `value_enum` takes, with their doc comments.
    pub choices: Vec<(String, String)>,
    pub help: String,
    pub requires: Vec<String>,
    pub conflicts: Vec<String>,
}

/// The options of the first `#[derive(Parser...)] struct` of `source`, in their order.
pub fn options(source: &str, constants: &[(String, String)]) -> Result<Vec<Opt>, String> {
    let start = source
        .find("#[derive(Parser")
        .ok_or("no #[derive(Parser)] struct")?;
    let body_start = source[start..]
        .find('{')
        .map(|at| start + at + 1)
        .ok_or("no body after #[derive(Parser)]")?;
    let body_end = source[body_start..]
        .find("\n}")
        .map(|at| body_start + at)
        .ok_or("the struct of #[derive(Parser)] does not end")?;
    let body = &source[body_start..body_end];

    let mut options = Vec::new();
    let mut docs: Vec<String> = Vec::new();
    let mut attributes = String::new();
    let mut depth = 0i32;
    for line in body.lines() {
        let trimmed = line.trim();
        if depth > 0 || trimmed.starts_with("#[arg") {
            attributes.push_str(trimmed);
            attributes.push(' ');
            depth += bracket_balance(trimmed);
            continue;
        }
        if let Some(doc) = trimmed.strip_prefix("///") {
            docs.push(doc.trim().to_string());
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("#[") {
            continue;
        }
        let (field, kind) = trimmed
            .trim_end_matches(',')
            .split_once(':')
            .ok_or_else(|| format!("not a field: {trimmed}"))?;
        let option = option(
            field.trim(),
            kind.trim(),
            &attributes,
            &docs.join(" "),
            source,
            constants,
        )?;
        options.push(option);
        docs.clear();
        attributes.clear();
    }
    Ok(options)
}

/// How much more `(` and `[` than `)` and `]` a line opens, outside its strings.
fn bracket_balance(line: &str) -> i32 {
    let mut balance = 0;
    let mut in_string = false;
    let mut escaped = false;
    for c in line.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '(' | '[' if !in_string => balance += 1,
            ')' | ']' if !in_string => balance -= 1,
            _ => {}
        }
    }
    balance
}

/// The `key = value` and bare `key` of `#[arg(...)] #[arg(...)]`, split at the commas outside
/// strings and brackets.
fn arguments(attributes: &str) -> Vec<(String, Option<String>)> {
    let mut parts = Vec::new();
    for attribute in attributes.split("#[arg(").skip(1) {
        let inner = attribute.trim().trim_end_matches(']').trim_end();
        let inner = inner.strip_suffix(')').unwrap_or(inner);
        let mut current = String::new();
        let (mut depth, mut in_string, mut escaped) = (0, false, false);
        for c in inner.chars() {
            match c {
                _ if escaped => escaped = false,
                '\\' if in_string => escaped = true,
                '"' => in_string = !in_string,
                '(' | '[' | '{' if !in_string => depth += 1,
                ')' | ']' | '}' if !in_string => depth -= 1,
                ',' if !in_string && depth == 0 => {
                    parts.push(std::mem::take(&mut current));
                    continue;
                }
                _ => {}
            }
            current.push(c);
        }
        parts.push(current);
    }
    parts
        .into_iter()
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once('=') {
            Some((key, value)) => (key.trim().to_string(), Some(value.trim().to_string())),
            None => (part, None),
        })
        .collect()
}

/// The text of a string literal `"..."`, its escapes read.
fn string_literal(literal: &str) -> Option<String> {
    let inner = literal.strip_prefix('"')?.strip_suffix('"')?;
    let mut text = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next()? {
                'n' => text.push(' '),
                other => text.push(other),
            }
        } else {
            text.push(c);
        }
    }
    Some(text)
}

/// The names of a list of names, `"a"` or `["a", "b"]`.
fn names(value: &str) -> Vec<String> {
    value
        .trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .filter_map(|name| string_literal(name.trim()))
        .collect()
}

fn option(
    field: &str,
    kind: &str,
    attributes: &str,
    docs: &str,
    source: &str,
    constants: &[(String, String)],
) -> Result<Opt, String> {
    let field = field.trim_start_matches("pub ").to_string();
    let mut opt = Opt {
        long: field.replace('_', "-"),
        help: docs.to_string(),
        ..Opt::default()
    };
    let switch = kind == "bool";
    opt.repeated = kind.starts_with("Vec<");
    let mut value_name = None;
    let mut value_enum = false;
    for (key, value) in arguments(attributes) {
        let text = value.as_deref().and_then(string_literal);
        match (key.as_str(), value.as_deref()) {
            ("short", None) => opt.short = field.chars().next(),
            ("short", Some(value)) => opt.short = value.trim_matches('\'').chars().next(),
            ("long", None) => {}
            ("long", Some(_)) => opt.long = text.ok_or("long = takes a string")?,
            ("help", Some(_)) => opt.help = text.ok_or("help = takes a string")?,
            ("value_name", Some(_)) => value_name = text,
            ("value_enum", None) => value_enum = true,
            ("num_args", Some("0..=1")) => opt.value_optional = true,
            ("default_value", Some(value)) => {
                opt.default = Some(text.unwrap_or_else(|| resolve(value, constants)))
            }
            ("default_value_t", Some(value)) => opt.default = Some(resolve(value, constants)),
            ("requires", Some(value)) => opt.requires = names(value),
            ("conflicts_with" | "conflicts_with_all", Some(value)) => {
                opt.conflicts.extend(names(value))
            }
            _ => {}
        }
    }
    let inner = kind
        .strip_prefix("Option<")
        .or_else(|| kind.strip_prefix("Vec<"))
        .map_or(kind, |inner| inner.trim_end_matches('>'));
    if value_enum {
        opt.choices = value_enum_choices(source, inner)?;
        if let Some(default) = &mut opt.default {
            // `AuthFlag::Offline` is written `offline`
            if let Some((_, variant)) = default.rsplit_once("::") {
                *default = kebab(variant);
            }
        }
    }
    if !switch {
        let name = value_name.unwrap_or_else(|| field.to_uppercase());
        opt.value = Some(name);
    }
    opt.field = field;
    Ok(opt)
}

/// `GameMode` → `game-mode`, as clap names the variants of a value enum.
fn kebab(name: &str) -> String {
    let mut text = String::new();
    for (at, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && at > 0 {
            text.push('-');
        }
        text.push(c.to_ascii_lowercase());
    }
    text
}

/// The variants of the enum `name` of `source`, kebab-case, with their doc comments.
fn value_enum_choices(source: &str, name: &str) -> Result<Vec<(String, String)>, String> {
    let head = format!("enum {name} {{");
    let start = source
        .find(&head)
        .ok_or_else(|| format!("the value enum {name} is not in the same file"))?
        + head.len();
    let end = source[start..]
        .find("\n}")
        .ok_or_else(|| format!("the enum {name} does not end"))?
        + start;
    let mut choices = Vec::new();
    let mut docs = Vec::new();
    for line in source[start..end].lines().map(str::trim) {
        if let Some(doc) = line.strip_prefix("///") {
            docs.push(doc.trim().to_string());
        } else if !line.is_empty() && !line.starts_with("//") && !line.starts_with('#') {
            let variant = line.trim_end_matches(',');
            choices.push((kebab(variant), docs.join(" ")));
            docs.clear();
        }
    }
    Ok(choices)
}

/// The value of a default written as an expression: a literal, or a constant whose definition
/// is a literal (`DEFAULT_PORT`, `MAX_PLAYERS as u32`). Left as written when it is neither.
fn resolve(expression: &str, constants: &[(String, String)]) -> String {
    let expression = expression.split(" as ").next().unwrap_or(expression).trim();
    if let Some(text) = string_literal(expression) {
        return text;
    }
    let last = expression.rsplit("::").next().unwrap_or(expression);
    let values: Vec<&String> = constants
        .iter()
        .filter(|(name, _)| name == last)
        .map(|(_, value)| value)
        .collect();
    match values.first() {
        // two constants of that name that differ: which one is meant is not known
        Some(value) if values.iter().all(|other| other == value) => {
            string_literal(value).unwrap_or_else(|| value.to_string())
        }
        _ => expression.to_string(),
    }
}

/// The constants of the folders of the game whose value is a literal, `(NAME, literal)`.
pub fn constants(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut constants = Vec::new();
    for folder in CONSTANT_FOLDERS {
        for file in rust_files(&root.join(folder))? {
            let text =
                fs::read_to_string(&file).map_err(|err| format!("{}: {err}", file.display()))?;
            constants.extend(text.lines().filter_map(literal_constant));
        }
    }
    Ok(constants)
}

/// `pub const NAME: T = <literal>;` → `(NAME, <literal>)`.
fn literal_constant(line: &str) -> Option<(String, String)> {
    let rest = line
        .trim()
        .trim_start_matches("pub ")
        .strip_prefix("const ")?;
    let (name, rest) = rest.split_once(':')?;
    let value = rest.split_once('=')?.1.trim().strip_suffix(';')?.trim();
    let value = if value.starts_with('"') && value.ends_with('"') {
        value.to_string()
    } else if !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || c == '_' || c == '.')
    {
        value.replace('_', "")
    } else {
        return None;
    };
    Some((name.trim().to_string(), value))
}

fn rust_files(folder: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries =
            fs::read_dir(&folder).map_err(|err| format!("{}: {err}", folder.display()))?;
        for entry in entries {
            let path = entry
                .map_err(|err| format!("{}: {err}", folder.display()))?
                .path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// How the option is written: `-p`, `--port <PORT>`.
fn usage(opt: &Opt) -> String {
    let mut usage = String::new();
    if let Some(short) = opt.short {
        usage.push_str(&format!("`-{short}`, "));
    }
    usage.push_str(&format!("`--{}", opt.long));
    match (&opt.value, opt.value_optional) {
        (Some(value), false) => usage.push_str(&format!(" <{value}>")),
        (Some(value), true) => usage.push_str(&format!(" [<{value}>]")),
        (None, _) => {}
    }
    usage.push('`');
    usage
}

/// The description of the option: its help, its values, what it needs and what it excludes.
fn description(opt: &Opt, all: &[Opt]) -> String {
    let long_of = |field: &str| {
        all.iter()
            .find(|other| other.field == field)
            .map_or(field.replace('_', "-"), |other| other.long.clone())
    };
    let mut text = opt.help.trim().to_string();
    if !text.is_empty() && !text.ends_with('.') {
        text.push('.');
    }
    if !opt.choices.is_empty() {
        let choices: Vec<String> = opt
            .choices
            .iter()
            .map(|(name, doc)| match doc.is_empty() {
                true => format!("`{name}`"),
                false => format!("`{name}` ({})", lowercase_first(doc.trim_end_matches('.'))),
            })
            .collect();
        text.push_str(&format!(" One of: {}.", choices.join(", ")));
    }
    if opt.repeated && !text.contains("several times") {
        text.push_str(" May be given several times.");
    }
    for field in &opt.requires {
        text.push_str(&format!(" Needs `--{}`.", long_of(field)));
    }
    if !opt.conflicts.is_empty() {
        let names: Vec<String> = opt
            .conflicts
            .iter()
            .map(|field| format!("`--{}`", long_of(field)))
            .collect();
        text.push_str(&format!(" Not with {}.", names.join(" or ")));
    }
    text.trim().replace('|', "\\|")
}

/// `A player` → `a player`, for a text that goes inside a sentence.
fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

/// The page, from the root of the repository.
pub fn page(root: &Path) -> Result<String, String> {
    let constants = constants(root)?;
    let sources: Vec<String> = PROGRAMS
        .iter()
        .map(|program| program.source.to_string())
        .collect();
    let mut page = format!(
        "# Command-line options\n\
         \n\
         <!-- Generated by `cargo xtask docs` from the clap `Args` of {}: do not edit. -->\n\
         \n\
         Both executables print their options with `--help` and their version with `--version`;\n\
         `--help` also lists the values an option takes when the code computes them (a world type,\n\
         a game mode). Under `cargo run`, the options go after `--`:\n\
         `cargo run -p rustcraft-game -- --player-name PlayerOne`. The release names the game\n\
         `rustcraft` and the server `rustcraft-server`; a build of the checkout names them\n\
         `client` and `server`.\n",
        sources.join(" and ")
    );
    for program in &PROGRAMS {
        let path = root.join(program.source);
        let source =
            fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
        let options =
            options(&source, &constants).map_err(|err| format!("{}: {err}", program.source))?;
        page.push_str(&format!(
            "\n## {} (`{}`)\n\n`{} [OPTIONS]`\n\n\
             | Option | Default | Description |\n\
             |--------|---------|-------------|\n",
            program.title, program.command, program.command
        ));
        for opt in &options {
            let default = opt
                .default
                .as_ref()
                .map_or("".to_string(), |value| format!("`{value}`"));
            page.push_str(&format!(
                "| {} | {default} | {} |\n",
                usage(opt),
                description(opt, &options)
            ));
        }
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARGS: &str = r#"
#[derive(clap::ValueEnum, Clone)]
enum AuthFlag {
    /// Anyone
    Offline,
    /// Accounts only
    Hub,
}

#[derive(Parser, Debug)]
#[command(version)]
struct Args {
    #[arg(short, long, default_value_t = DEFAULT_PORT)]
    port: u16,

    /// Reads the files, and exits
    #[arg(long, value_name = "DIR", num_args = 0..=1, default_missing_value = "")]
    check: Option<String>,

    /// Lists every note
    #[arg(long, requires = "check")]
    verbose: bool,

    #[arg(
        long,
        help = "The hub, \"https\" only"
    )]
    hub: String,

    /// Who joins
    #[arg(long, value_enum, default_value_t = AuthFlag::Offline)]
    auth: AuthFlag,

    /// An operator
    #[arg(long = "op", value_name = "NAME", conflicts_with_all = ["check", "verbose"])]
    ops: Vec<String>,
}
"#;

    fn parsed() -> Vec<Opt> {
        let constants = vec![("DEFAULT_PORT".to_string(), "8000".to_string())];
        options(ARGS, &constants).unwrap()
    }

    #[test]
    fn every_field_of_the_args_is_an_option_with_its_names_and_value() {
        let options = parsed();
        let longs: Vec<&str> = options.iter().map(|opt| opt.long.as_str()).collect();
        assert_eq!(longs, ["port", "check", "verbose", "hub", "auth", "op"]);
        assert_eq!(options[0].short, Some('p'));
        assert_eq!(options[0].value.as_deref(), Some("PORT"));
        assert!(options[1].value_optional);
        assert_eq!(options[2].value, None, "a bool is a switch");
        assert!(options[5].repeated);
        assert_eq!(options[5].value.as_deref(), Some("NAME"));
    }

    #[test]
    fn a_default_written_as_a_constant_or_a_variant_shows_its_value() {
        let options = parsed();
        assert_eq!(options[0].default.as_deref(), Some("8000"));
        assert_eq!(options[4].default.as_deref(), Some("offline"));
        let choices: Vec<&str> = options[4]
            .choices
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(choices, ["offline", "hub"]);
    }

    #[test]
    fn the_help_attribute_wins_over_the_doc_comment_and_keeps_its_quotes() {
        let options = parsed();
        assert_eq!(options[3].help, "The hub, \"https\" only");
        assert_eq!(options[1].help, "Reads the files, and exits");
    }

    #[test]
    fn what_an_option_needs_or_excludes_is_written_with_the_names_typed() {
        let options = parsed();
        assert!(description(&options[2], &options).contains("Needs `--check`"));
        let op = description(&options[5], &options);
        assert!(op.contains("Not with `--check` or `--verbose`"), "{op}");
    }

    #[test]
    fn only_constants_of_a_literal_value_are_read() {
        assert_eq!(
            literal_constant("pub const DEFAULT_PORT: u16 = 8_000;"),
            Some(("DEFAULT_PORT".to_string(), "8000".to_string()))
        );
        assert_eq!(
            literal_constant("const HUB: &str = \"https://hub\";").map(|(_, value)| value),
            Some("\"https://hub\"".to_string())
        );
        assert_eq!(literal_constant("pub const ALL: [u8; 2] = make();"), None);
    }
}
