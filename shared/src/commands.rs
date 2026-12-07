//! The syntax of the chat commands, and what the chat suggests for a command being typed. The
//! server reads the commands in `server::network::commands`, whose tests check that it answers
//! the usages of this module.

use std::ops::Range;

use rustcraft_protocol::cosmetics::CosmeticKind;
use serde::{Deserialize, Serialize};

use crate::world::{Biomes, ItemId, BASE_NAMESPACE};

/// What the mods of the server add to the commands, as it tells the client: the chat suggests
/// them, and accepts them.
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone, Default)]
pub struct ModNames {
    /// Their commands, by name; their arguments are not known, so any is accepted.
    pub commands: Vec<String>,
    /// Their places of `/locate`, such as `abyss`.
    pub places: Vec<String>,
    /// The items whose right clicks go to them (`registry.on-use-item`), in place of what the
    /// items do: the client predicts nothing of them (`Player::scripted_items`).
    pub used_items: Vec<crate::world::ItemId>,
}

/// A coordinate of `/tp`, in blocks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Coordinate {
    /// `12`, `-3.5`: where in the world. A whole x or z is the middle of its block, a y the
    /// height of the feet.
    Absolute(f32),
    /// `~`, `~-10`: so far from where the player is.
    Relative(f32),
}

impl Coordinate {
    /// The coordinate `word` writes, if any.
    pub fn parse(word: &str) -> Option<Coordinate> {
        let number = |word: &str| word.parse::<f32>().ok().filter(|value| value.is_finite());
        match word.strip_prefix('~') {
            Some("") => Some(Coordinate::Relative(0.0)),
            Some(offset) => number(offset).map(Coordinate::Relative),
            None => number(word).map(Coordinate::Absolute),
        }
    }

    /// The coordinate from `current`, that of the player on its axis; `centred` for x and z,
    /// whose whole numbers are taken to the middle of their block.
    pub fn from(self, current: f32, centred: bool) -> f32 {
        match self {
            Coordinate::Absolute(value) if centred && value.fract() == 0.0 => value + 0.5,
            Coordinate::Absolute(value) => value,
            Coordinate::Relative(offset) => current + offset,
        }
    }
}

/// An argument of a command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Arg {
    /// One of these words.
    Word(&'static [&'static str]),
    /// One of these words, or a place of `/locate` the mods of the server add.
    Place(&'static [&'static str]),
    /// The name of an item, such as `oak_log`.
    Item,
    /// A whole number above 0.
    Count,
    /// The number of a thing in a list, from 1: an order of `/orders`.
    Number,
    /// The key of a biome, such as `jungle` or `rustcraft:jungle`. The biomes of the base game
    /// are suggested; those the mods of the server add are only known to it.
    Biome,
    /// A coordinate of `/tp`, called so in the usage: a number, or `~` and an offset
    /// (`Coordinate`).
    Coordinate(&'static str),
    /// The name of a player, who may be offline: any word.
    Player,
    /// The rest of the line, which may be left out: the reason of a `/kick` or a `/ban`. It is
    /// the last argument of its command.
    Reason,
    /// The rest of the line, which may not be left out: the reason of a `/report`. It is the
    /// last argument of its command.
    Why,
    /// The address of a server, `host:port` (`rustcraft_protocol::normalize_address`).
    Address,
    /// A name to give: any word, which the server checks.
    Name,
    /// The id of a cosmetic of the Workshop, or the kind `/workshop unequip` takes off
    /// (`rustcraft_protocol::cosmetics`).
    Cosmetic,
}

impl Arg {
    /// How the usage shows the argument: its word when it has a single one, else `<day|night>`,
    /// `<item>` or `<count>`.
    pub fn placeholder(&self) -> String {
        match self {
            Arg::Word([word]) => word.to_string(),
            Arg::Word(words) | Arg::Place(words) => format!("<{}>", words.join("|")),
            Arg::Item => "<item>".into(),
            Arg::Count => "<count>".into(),
            Arg::Number => "<number>".into(),
            Arg::Biome => "<biome>".into(),
            Arg::Coordinate(axis) => format!("<{axis}>"),
            Arg::Player => "<player>".into(),
            Arg::Reason => "[reason]".into(),
            Arg::Why => "<reason>".into(),
            Arg::Address => "<host:port>".into(),
            Arg::Name => "<name>".into(),
            Arg::Cosmetic => "<cosmetic>".into(),
        }
    }

    /// The values to suggest, lowercase: none for a count, a player or a reason.
    fn values(&self, mods: &ModNames) -> Vec<String> {
        match self {
            Arg::Word(words) => words.iter().map(|word| word.to_string()).collect(),
            Arg::Place(words) => words
                .iter()
                .map(|word| word.to_string())
                .chain(mods.places.iter().cloned())
                .collect(),
            Arg::Item => ItemId::all().map(|item| item.name()).collect(),
            Arg::Count
            | Arg::Number
            | Arg::Coordinate(_)
            | Arg::Player
            | Arg::Reason
            | Arg::Why
            | Arg::Address
            | Arg::Name => Vec::new(),
            Arg::Cosmetic => rustcraft_protocol::cosmetics::COSMETICS
                .iter()
                .map(|cosmetic| cosmetic.id.to_string())
                .chain(CosmeticKind::ALL.map(|kind| kind.name().to_string()))
                .collect(),
            Arg::Biome => Biomes::vanilla()
                .defs()
                .iter()
                .map(|def| {
                    def.key
                        .strip_prefix(BASE_NAMESPACE)
                        .unwrap_or(&def.key)
                        .to_string()
                })
                .collect(),
        }
    }

    /// Whether the server reads `word` as a value of the argument.
    fn accepts(&self, word: &str, mods: &ModNames) -> bool {
        match self {
            Arg::Word(words) => words.contains(&word),
            Arg::Place(words) => {
                words.contains(&word) || mods.places.iter().any(|place| place == word)
            }
            Arg::Item => ItemId::from_name(word).is_some(),
            Arg::Count | Arg::Number => word.parse::<u32>().is_ok_and(|count| count > 0),
            Arg::Coordinate(_) => Coordinate::parse(word).is_some(),
            Arg::Address => rustcraft_protocol::normalize_address(word).is_some(),
            Arg::Cosmetic => {
                rustcraft_protocol::cosmetics::cosmetic_of(word).is_some()
                    || CosmeticKind::parse(word).is_some()
            }
            // a biome of a mod is checked by the server
            Arg::Biome | Arg::Player | Arg::Reason | Arg::Why | Arg::Name => true,
        }
    }
}

/// A command: its name, typed after the `/`, then its arguments.
#[derive(Debug, PartialEq)]
pub struct CommandSyntax {
    pub name: &'static str,
    pub args: &'static [Arg],
}

impl CommandSyntax {
    /// The command and the placeholders of its arguments, word by word: `/give`, `<item>`,
    /// `<count>`.
    pub fn usage_words(&self) -> Vec<String> {
        let name = format!("/{}", self.name);
        std::iter::once(name)
            .chain(self.args.iter().map(Arg::placeholder))
            .collect()
    }

    /// `/give <item> <count>`
    pub fn usage(&self) -> String {
        self.usage_words().join(" ")
    }

    /// The answer of the server to a wrong `word` for `arg`.
    fn error(&self, arg: &Arg, word: &str) -> String {
        match arg {
            Arg::Word(_) | Arg::Place(_) => format!("Usage: {}", self.usage()),
            Arg::Item => format!("Unknown item: {word}"),
            Arg::Count => format!("Invalid count: {word}"),
            Arg::Number => format!("Invalid number: {word}"),
            Arg::Coordinate(_) => format!("Invalid coordinate: {word}"),
            Arg::Biome => format!("Unknown biome: {word}"),
            Arg::Address => format!("Invalid address: {word}"),
            Arg::Player | Arg::Reason | Arg::Why | Arg::Name | Arg::Cosmetic => {
                format!("Usage: {}", self.usage())
            }
        }
    }
}

/// Every command, by name. On a dedicated server, every one but `/list`, `/orders`, `/report`,
/// `/party`, `/night`, `/soiree`, `/profile` and `/workshop` is an operator's
/// (`server::network::commands::refusal`).
pub const COMMANDS: &[CommandSyntax] = &[
    CommandSyntax {
        name: "ban",
        args: &[Arg::Player, Arg::Reason],
    },
    CommandSyntax {
        name: "deop",
        args: &[Arg::Player],
    },
    CommandSyntax {
        name: "difficulty",
        args: &[Arg::Word(&["peaceful", "easy", "normal", "hard"])],
    },
    CommandSyntax {
        name: "gamemode",
        args: &[Arg::Word(&["creative", "survival", "adventure"])],
    },
    CommandSyntax {
        name: "gamerule",
        args: &[
            Arg::Word(&crate::world::WorldRules::NAMES),
            Arg::Word(&["true", "false"]),
        ],
    },
    CommandSyntax {
        name: "give",
        args: &[Arg::Item, Arg::Count],
    },
    CommandSyntax {
        name: "kick",
        args: &[Arg::Player, Arg::Reason],
    },
    CommandSyntax {
        name: "list",
        args: &[],
    },
    CommandSyntax {
        name: "locate",
        // but for a biome, it stops after its first word
        args: &[
            Arg::Place(&[
                "biome",
                "village",
                "ruin",
                "crypt",
                "sanctuary",
                "temple",
                "fortress",
                "sunken_city",
                "shipwreck",
                "lush_caves",
                "crystal_caves",
                "basalt_galleries",
            ]),
            Arg::Biome,
        ],
    },
    CommandSyntax {
        name: "night",
        args: &[Arg::Word(&["vote", "stop"]), Arg::Number],
    },
    CommandSyntax {
        name: "op",
        args: &[Arg::Player],
    },
    CommandSyntax {
        name: "orders",
        args: &[Arg::Word(&["list", "take", "drop"]), Arg::Number],
    },
    CommandSyntax {
        name: "pardon",
        args: &[Arg::Player],
    },
    CommandSyntax {
        name: "party",
        args: &[
            Arg::Word(&["invite", "accept", "leave", "kick", "list"]),
            Arg::Player,
        ],
    },
    CommandSyntax {
        name: "profile",
        args: &[],
    },
    CommandSyntax {
        name: "reload",
        args: &[],
    },
    CommandSyntax {
        name: "report",
        args: &[Arg::Player, Arg::Why],
    },
    CommandSyntax {
        name: "savemap",
        args: &[
            Arg::Name,
            Arg::Coordinate("x1"),
            Arg::Coordinate("y1"),
            Arg::Coordinate("z1"),
            Arg::Coordinate("x2"),
            Arg::Coordinate("y2"),
            Arg::Coordinate("z2"),
        ],
    },
    CommandSyntax {
        name: "soiree",
        args: &[Arg::Word(&["vote", "stop"]), Arg::Number],
    },
    CommandSyntax {
        name: "time",
        args: &[Arg::Word(&["set"]), Arg::Word(&["day", "night"])],
    },
    CommandSyntax {
        name: "tp",
        args: &[
            Arg::Coordinate("x"),
            Arg::Coordinate("y"),
            Arg::Coordinate("z"),
        ],
    },
    CommandSyntax {
        name: "transfer",
        args: &[Arg::Player, Arg::Address],
    },
    CommandSyntax {
        name: "weather",
        args: &[Arg::Word(&["clear", "rain", "thunder"])],
    },
    CommandSyntax {
        name: "whitelist",
        // `/whitelist on`, `off` and `list` stop after their first word
        args: &[
            Arg::Word(&["on", "off", "add", "remove", "list"]),
            Arg::Player,
        ],
    },
    CommandSyntax {
        name: "workshop",
        args: &[Arg::Word(&["buy", "equip", "unequip"]), Arg::Cosmetic],
    },
];

/// A value the word being typed may become.
#[derive(Debug, PartialEq)]
pub struct Suggestion {
    pub text: String,
    /// The bytes of `text` that the word typed matches.
    pub matched: Range<usize>,
    /// The arguments that follow a command name, such as `<item> <count>`; empty for the other
    /// words.
    pub detail: String,
}

/// What the chat shows for a command being typed.
#[derive(Debug, PartialEq, Default)]
pub struct Completion {
    /// Where the word being typed starts in the line, in bytes: a suggestion replaces the word.
    pub word_start: usize,
    /// The values that start with the word, then those that contain it, each in alphabetical
    /// order. None when the word is a value already, and the only one that matches.
    pub suggestions: Vec<Suggestion>,
    /// The usage of the command, word by word, once its name is known.
    pub usage: Vec<String>,
    /// The word of `usage` being typed, if any.
    pub current: Option<usize>,
    /// Whether an argument follows the word typed: a suggestion taken brings a space with it.
    pub more: bool,
    /// What the server would answer to the line, when it is already wrong.
    pub error: Option<String>,
}

/// What to suggest for `line`, the text of the chat before the caret, or `None` when it is not a
/// command. `mods` is what the mods of the server add: commands, whose arguments are not known,
/// so any is accepted, and places of `/locate`.
pub fn complete(line: &str, mods: &ModNames) -> Option<Completion> {
    let mod_commands = &mods.commands[..];
    let typed = line.strip_prefix('/')?;
    let word_start = typed
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(at, c)| at + c.len_utf8());
    let word = &typed[word_start..];
    let before: Vec<&str> = typed[..word_start].split_whitespace().collect();
    let mut completion = Completion {
        word_start: word_start + 1,
        ..Completion::default()
    };

    let Some((&name, typed_args)) = before.split_first() else {
        let names = COMMANDS
            .iter()
            .map(|command| {
                let detail = command.usage_words()[1..].join(" ");
                (command.name.to_string(), detail)
            })
            .chain(
                mod_commands
                    .iter()
                    .map(|name| (name.clone(), String::new())),
            );
        completion.suggestions = suggest(word, names);
        // every command but one typed in full takes arguments
        completion.more = find(word).is_none_or(|command| !command.args.is_empty());
        if let Some(command) = find(word) {
            completion.usage = command.usage_words();
            completion.current = Some(0);
        } else if mod_commands.iter().any(|name| name == word) {
            completion.usage = vec![format!("/{word}")];
            completion.current = Some(0);
        } else if completion.suggestions.is_empty() && !word.is_empty() {
            completion.error = Some(format!("Unknown command: /{word}"));
        }
        return Some(completion);
    };
    let Some(command) = find(name) else {
        if mod_commands.iter().any(|mod_command| mod_command == name) {
            completion.usage = vec![format!("/{name}")];
        } else {
            completion.error = Some(format!("Unknown command: /{name}"));
        }
        return Some(completion);
    };
    completion.usage = command.usage_words();
    // a name between quotes may hold spaces: its words are not arguments
    if command.args.contains(&Arg::Player) && typed.contains('"') {
        return Some(completion);
    }
    for (arg, typed) in command.args.iter().zip(typed_args) {
        if !arg.accepts(typed, mods) {
            completion.error = Some(command.error(arg, typed));
            return Some(completion);
        }
    }
    // a reason takes every word left
    let index = match command.args.last() {
        Some(Arg::Reason | Arg::Why) => typed_args.len().min(command.args.len() - 1),
        _ => typed_args.len(),
    };
    let Some(arg) = command.args.get(index) else {
        if !word.is_empty() {
            completion.error = Some(format!("Usage: {}", command.usage()));
        }
        return Some(completion);
    };
    completion.current = Some(index + 1);
    completion.more = index + 1 < command.args.len();
    completion.suggestions = suggest(
        word,
        arg.values(mods).into_iter().map(|v| (v, String::new())),
    );
    if completion.suggestions.is_empty() && !word.is_empty() && !arg.accepts(word, mods) {
        completion.error = Some(command.error(arg, word));
    }
    Some(completion)
}

/// The command called `name`.
fn find(name: &str) -> Option<&'static CommandSyntax> {
    COMMANDS.iter().find(|command| command.name == name)
}

/// The `(value, detail)` of `values`, lowercase, that contain `word` in any case: those that start
/// with it first.
fn suggest(word: &str, values: impl IntoIterator<Item = (String, String)>) -> Vec<Suggestion> {
    let word = word.to_lowercase();
    let (mut starting, mut containing): (Vec<Suggestion>, Vec<Suggestion>) = values
        .into_iter()
        .filter_map(|(text, detail)| {
            let at = text.find(&word)?;
            Some(Suggestion {
                matched: at..at + word.len(),
                text,
                detail,
            })
        })
        .partition(|suggestion| suggestion.matched.start == 0);
    starting.sort_by(|a, b| a.text.cmp(&b.text));
    containing.sort_by(|a, b| a.text.cmp(&b.text));
    starting.append(&mut containing);
    if let [only] = &starting[..] {
        if only.text == word {
            starting.clear();
        }
    }
    starting
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(completion: &Completion) -> Vec<&str> {
        completion
            .suggestions
            .iter()
            .map(|suggestion| suggestion.text.as_str())
            .collect()
    }

    #[test]
    fn only_a_line_starting_with_a_slash_is_completed() {
        assert_eq!(complete("hello", &ModNames::default()), None);
        assert_eq!(complete(" /time", &ModNames::default()), None);
        assert!(complete("/", &ModNames::default()).is_some());
    }

    #[test]
    fn a_slash_alone_suggests_every_command_with_its_arguments() {
        let completion = complete("/", &ModNames::default()).unwrap();
        assert_eq!(completion.word_start, 1);
        assert_eq!(
            texts(&completion),
            [
                "ban",
                "deop",
                "difficulty",
                "gamemode",
                "gamerule",
                "give",
                "kick",
                "list",
                "locate",
                "night",
                "op",
                "orders",
                "pardon",
                "party",
                "profile",
                "reload",
                "report",
                "savemap",
                "soiree",
                "time",
                "tp",
                "transfer",
                "weather",
                "whitelist",
                "workshop"
            ]
        );
        let detail = |name| {
            let suggestion = completion.suggestions.iter().find(|s| s.text == name);
            suggestion.unwrap().detail.as_str()
        };
        assert_eq!(detail("ban"), "<player> [reason]");
        assert_eq!(detail("deop"), "<player>");
        assert_eq!(detail("party"), "<invite|accept|leave|kick|list> <player>");
        assert_eq!(detail("night"), "<vote|stop> <number>");
        assert_eq!(detail("workshop"), "<buy|equip|unequip> <cosmetic>");
        assert_eq!(detail("difficulty"), "<peaceful|easy|normal|hard>");
        assert_eq!(detail("gamemode"), "<creative|survival|adventure>");
        assert_eq!(
            detail("gamerule"),
            "<pvp|hunger|mob_spawning|natural_regen|fall_damage|item_drops|daylight_cycle|weather|sliding|mantling|wall_kicking|gliding|flapping|grappling|ziplining|bouncing|blinking|climbing|blast_breaking|rift_pearls> <true|false>"
        );
        assert_eq!(detail("give"), "<item> <count>");
        assert_eq!(detail("list"), "");
        assert_eq!(
            detail("locate"),
            "<biome|village|ruin|crypt|sanctuary|temple|fortress|sunken_city|shipwreck|lush_caves|crystal_caves|basalt_galleries> <biome>"
        );
        assert_eq!(detail("report"), "<player> <reason>");
        assert_eq!(detail("time"), "set <day|night>");
        assert_eq!(detail("tp"), "<x> <y> <z>");
        assert_eq!(detail("weather"), "<clear|rain|thunder>");
        assert_eq!(detail("whitelist"), "<on|off|add|remove|list> <player>");
        assert_eq!(completion.error, None);
        assert!(completion.usage.is_empty());
    }

    #[test]
    fn the_difficulty_is_completed() {
        let completion = complete("/difficulty p", &ModNames::default()).unwrap();
        assert_eq!(texts(&completion), ["peaceful"]);
        let completion = complete("/diff", &ModNames::default()).unwrap();
        assert_eq!(texts(&completion), ["difficulty"]);
    }

    #[test]
    fn a_biome_is_completed_from_those_of_the_base_game_and_any_is_accepted() {
        let completion = complete("/locate biome jun", &ModNames::default()).unwrap();
        assert_eq!(texts(&completion), ["jungle", "jungle_edge"]);
        assert_eq!(
            completion.usage,
            [
                "/locate",
                "<biome|village|ruin|crypt|sanctuary|temple|fortress|sunken_city|shipwreck|lush_caves|crystal_caves|basalt_galleries>",
                "<biome>"
            ]
        );
        assert_eq!(completion.current, Some(2));
        // the biome of a mod of the server, which only the server knows
        let completion = complete("/locate biome mymod:mangrove", &ModNames::default()).unwrap();
        assert_eq!(completion.error, None);
        let completion = complete("/locate jungle", &ModNames::default()).unwrap();
        assert_eq!(
            completion.error.as_deref(),
            Some(
                "Usage: /locate <biome|village|ruin|crypt|sanctuary|temple|fortress|sunken_city|shipwreck|lush_caves|crystal_caves|basalt_galleries> <biome>"
            )
        );
    }

    #[test]
    fn the_name_of_a_command_is_completed_from_its_start() {
        let completion = complete("/ti", &ModNames::default()).unwrap();
        assert_eq!(texts(&completion), ["time"]);
        assert_eq!(completion.suggestions[0].matched, 0..2);
        // typed in full, it is not suggested again, and its usage shows
        let completion = complete("/time", &ModNames::default()).unwrap();
        assert!(completion.suggestions.is_empty());
        assert_eq!(completion.usage, ["/time", "set", "<day|night>"]);
        assert_eq!(completion.current, Some(0));
        assert!(completion.more);
    }

    #[test]
    fn an_unknown_command_is_told_as_it_is_typed() {
        let completion = complete("/fly", &ModNames::default()).unwrap();
        assert!(completion.suggestions.is_empty());
        assert_eq!(completion.error.as_deref(), Some("Unknown command: /fly"));
        let completion = complete("/fly high", &ModNames::default()).unwrap();
        assert_eq!(completion.error.as_deref(), Some("Unknown command: /fly"));
    }

    #[test]
    fn the_commands_of_the_mods_are_suggested_and_take_any_argument() {
        let mods = ModNames {
            commands: vec!["tower".to_string()],
            ..ModNames::default()
        };
        assert!(texts(&complete("/", &mods).unwrap()).contains(&"tower"));
        assert_eq!(texts(&complete("/to", &mods).unwrap()), ["tower"]);
        let completion = complete("/tower", &mods).unwrap();
        assert_eq!(completion.error, None);
        assert_eq!(completion.usage, ["/tower"]);
        let completion = complete("/tower 12 high", &mods).unwrap();
        assert_eq!(completion.error, None);
        assert_eq!(completion.usage, ["/tower"]);
    }

    #[test]
    fn the_places_of_the_mods_are_suggested_and_accepted_by_locate() {
        let mods = ModNames {
            places: vec!["abyss".to_string()],
            ..ModNames::default()
        };
        assert_eq!(texts(&complete("/locate aby", &mods).unwrap()), ["abyss"]);
        assert_eq!(complete("/locate abyss", &mods).unwrap().error, None);
        let unknown = complete("/locate abyss", &ModNames::default()).unwrap();
        assert!(unknown.error.is_some());
    }

    #[test]
    fn tp_takes_three_coordinates_each_a_number_or_an_offset() {
        let completion = complete("/tp 12 ~ ~-3.5", &ModNames::default()).unwrap();
        assert_eq!(completion.error, None);
        assert_eq!(completion.usage, ["/tp", "<x>", "<y>", "<z>"]);
        let completion = complete("/tp 12 up", &ModNames::default()).unwrap();
        assert_eq!(completion.error.as_deref(), Some("Invalid coordinate: up"));
        assert_eq!(Coordinate::parse("~"), Some(Coordinate::Relative(0.0)));
        assert_eq!(Coordinate::parse("-7"), Some(Coordinate::Absolute(-7.0)));
        for wrong in ["", "~~", "nan", "inf", "~x"] {
            assert_eq!(Coordinate::parse(wrong), None, "{wrong}");
        }
        assert_eq!(Coordinate::Absolute(12.0).from(3.0, true), 12.5);
        assert_eq!(Coordinate::Absolute(12.0).from(3.0, false), 12.0);
        assert_eq!(Coordinate::Absolute(-0.25).from(3.0, true), -0.25);
        assert_eq!(Coordinate::Relative(-2.0).from(3.0, true), 1.0);
    }

    #[test]
    fn the_arguments_are_suggested_in_turn() {
        let completion = complete("/time ", &ModNames::default()).unwrap();
        assert_eq!(completion.word_start, 6);
        assert_eq!(texts(&completion), ["set"]);
        assert_eq!(completion.current, Some(1));
        assert!(completion.more);

        let completion = complete("/time set n", &ModNames::default()).unwrap();
        assert_eq!(completion.word_start, 10);
        assert_eq!(texts(&completion), ["night"]);
        assert_eq!(completion.current, Some(2));
        assert!(!completion.more);
    }

    #[test]
    fn items_that_start_with_the_word_come_before_those_that_contain_it() {
        // the order is checked on the items of the base content, whatever the packs add
        let base = crate::content::Content::load(&crate::content::folder(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data"),
        ))
        .unwrap();
        let of_base = |completion: &Completion| -> Vec<String> {
            texts(completion)
                .into_iter()
                .filter(|text| base.item_names.iter().any(|name| name == text))
                .map(str::to_owned)
                .collect()
        };
        let completion = complete("/give LOG", &ModNames::default()).unwrap();
        assert_eq!(
            of_base(&completion),
            [
                "acacia_log",
                "jungle_log",
                "oak_log",
                "spruce_log",
                "willow_log"
            ]
        );
        // a pack's item may come first (the Abyss's `abyss_leaning_log`): the first of the base's
        let first = completion
            .suggestions
            .iter()
            .find(|suggestion| suggestion.text == "acacia_log")
            .unwrap();
        assert_eq!(first.matched, 7..10);
        let completion = complete("/give s", &ModNames::default()).unwrap();
        assert_eq!(
            of_base(&completion)[..6],
            [
                "saddle",
                "sand",
                "seagrass",
                "shardling_spawn_egg",
                "sheep_spawn_egg",
                "shepherd_spawn_egg"
            ]
        );
        // `stone` is a value, the stone tools start with it, and `cobblestone` contains it
        assert_eq!(
            of_base(&complete("/give stone", &ModNames::default()).unwrap()),
            [
                "stone",
                "stone_axe",
                "stone_button",
                "stone_hoe",
                "stone_low_wall",
                "stone_pickaxe",
                "stone_saw",
                "stone_shovel",
                "stone_slab",
                "stone_stairs",
                "stone_sword",
                "chiseled_limestone",
                "chiseled_stone",
                "cobblestone",
                "cobblestone_low_wall",
                "cobblestone_slab",
                "cobblestone_stairs",
                "geodestone",
                "hewn_stone",
                "hewn_stone_low_wall",
                "hewn_stone_slab",
                "hewn_stone_stairs",
                "limestone",
                "limestone_low_wall",
                "limestone_slab",
                "limestone_stairs",
                "polished_limestone",
                "polished_stone",
                "wardstone"
            ]
        );
        assert_eq!(
            complete("/give", &ModNames::default()).unwrap().suggestions,
            []
        );
        // the items of the base content (the engine's and those its files add), and those of the
        // packs, however many the packs declare
        let of_packs = crate::content::content().item_names.len() - base.item_names.len();
        assert_eq!(
            complete("/give ", &ModNames::default())
                .unwrap()
                .suggestions
                .len(),
            base.item_names.len() + of_packs
        );
    }

    #[test]
    fn a_count_is_not_suggested_but_its_place_is_shown() {
        let completion = complete("/give dirt ", &ModNames::default()).unwrap();
        assert!(completion.suggestions.is_empty());
        assert_eq!(completion.usage, ["/give", "<item>", "<count>"]);
        assert_eq!(completion.current, Some(2));
        assert_eq!(completion.error, None);
        assert_eq!(
            complete("/give dirt 64", &ModNames::default())
                .unwrap()
                .error,
            None
        );
    }

    #[test]
    fn a_wrong_argument_is_told_with_the_answer_of_the_server() {
        let error = |line| complete(line, &ModNames::default()).unwrap().error;
        assert_eq!(
            error("/give emerald 3").as_deref(),
            Some("Unknown item: emerald")
        );
        assert_eq!(error("/give xyz").as_deref(), Some("Unknown item: xyz"));
        assert_eq!(error("/give dirt 0").as_deref(), Some("Invalid count: 0"));
        assert_eq!(error("/give dirt x").as_deref(), Some("Invalid count: x"));
        let usage = Some("Usage: /time set <day|night>");
        assert_eq!(error("/time add").as_deref(), usage);
        assert_eq!(error("/time set noon").as_deref(), usage);
        assert_eq!(error("/time set day 1").as_deref(), usage);
        // a word typed in full, with nothing after it, is fine
        assert_eq!(error("/time set day "), None);
        assert_eq!(error("/time set da"), None);
    }

    #[test]
    fn the_weathers_suggested_are_those_the_server_knows() {
        let completion = complete("/weather ", &ModNames::default()).unwrap();
        let names: Vec<&str> = crate::world::WeatherKind::ALL
            .iter()
            .map(|kind| kind.name())
            .collect();
        assert_eq!(texts(&completion), names);
        assert_eq!(
            complete("/weather snow", &ModNames::default())
                .unwrap()
                .error
                .as_deref(),
            Some("Usage: /weather <clear|rain|thunder>")
        );
    }

    #[test]
    fn a_reason_takes_every_word_left_and_may_be_left_out() {
        let completion = complete("/kick ", &ModNames::default()).unwrap();
        assert_eq!(completion.usage, ["/kick", "<player>", "[reason]"]);
        assert_eq!(completion.current, Some(1));
        assert!(completion.suggestions.is_empty());
        assert!(completion.more);
        let completion = complete("/ban steve griefed my house", &ModNames::default()).unwrap();
        assert_eq!(completion.error, None);
        assert_eq!(completion.current, Some(2));
        assert!(!completion.more);
        assert_eq!(
            complete("/pardon steve", &ModNames::default())
                .unwrap()
                .error,
            None
        );
        assert_eq!(
            complete("/pardon steve now", &ModNames::default())
                .unwrap()
                .error
                .as_deref(),
            Some("Usage: /pardon <player>")
        );
    }

    #[test]
    fn the_whitelist_actions_are_completed() {
        let completion = complete("/whitelist r", &ModNames::default()).unwrap();
        assert_eq!(texts(&completion), ["remove"]);
        assert!(completion.more);
        let completion = complete("/whitelist add ", &ModNames::default()).unwrap();
        assert_eq!(completion.current, Some(2));
        assert_eq!(
            complete("/whitelist add alex", &ModNames::default())
                .unwrap()
                .error,
            None
        );
    }
}
