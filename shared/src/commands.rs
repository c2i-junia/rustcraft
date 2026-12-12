//! The syntax of the chat commands, and what the chat suggests for a command being typed. The
//! server reads the commands in `server::network::commands`, whose tests check that it answers
//! the usages of this module.

use std::collections::BTreeMap;
use std::ops::Range;

use rustcraft_protocol::cosmetics::CosmeticKind;
use serde::{Deserialize, Serialize};

use crate::players::effects::EffectKind;
use crate::vehicles::blueprint::block_of_name;
use crate::world::world_edit::{may_put, Fill, Mask, Material, Shape, MAX_MATERIAL_BLOCKS};
use crate::world::{Biomes, BlockId, Enchantment, ItemId, MobId, MobKind, BASE_NAMESPACE};

/// The two corners of a box, both included.
macro_rules! box_then {
    ($($arg:expr),*) => {
        &[
            Arg::Coordinate("x1"),
            Arg::Coordinate("y1"),
            Arg::Coordinate("z1"),
            Arg::Coordinate("x2"),
            Arg::Coordinate("y2"),
            Arg::Coordinate("z2"),
            $($arg),*
        ]
    };
}

/// What the mods of the server add to the commands, as it tells the client: the chat suggests
/// them, and accepts them.
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone, Default)]
pub struct ModNames {
    /// Their commands, by name. Any argument is accepted: the mod checks them.
    pub commands: Vec<String>,
    /// The usage each of them registered (`/play <floor|course>`), by name, from which the chat
    /// shows their arguments and suggests their values (`mod_args`).
    pub usages: BTreeMap<String, String>,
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
    /// A whole number above 0 that the usage names: the power of a `/disaster`.
    Amount(&'static str),
    /// The key of a biome, such as `jungle` or `rustcraft:jungle`. The biomes of the base game
    /// are suggested; those the mods of the server add are only known to it.
    Biome,
    /// A coordinate of `/tp`, called so in the usage: a number, or `~` and an offset
    /// (`Coordinate`).
    Coordinate(&'static str),
    /// The name of a player, who may be offline: any word.
    Player,
    /// The x of `/tp`, or the player it takes its author to: any word.
    Destination,
    /// The rest of the line, which may be left out: the reason of a `/kick` or a `/ban`. It is
    /// the last argument of its command.
    Reason,
    /// The rest of the line, which may not be left out: the reason of a `/report`. It is the
    /// last argument of its command.
    Why,
    /// The rest of the line, which may be left out: what `/claude` tells Claude (alone, it opens
    /// the threads of Claude). It is the last argument of its command.
    Message,
    /// The address of a server, `host:port` (`rustcraft_protocol::normalize_address`).
    Address,
    /// A name to give: any word, which the server checks.
    Name,
    /// The id of a cosmetic of the Workshop, or the kind `/workshop unequip` takes off
    /// (`rustcraft_protocol::cosmetics`).
    Cosmetic,
    /// A size in blocks, which may be left out: that of `/giant`, which the server brings
    /// within the sizes of the giants. It is the last argument of its command.
    Size,
    /// The name of a block, such as `stone`, or `air`.
    Block,
    /// What `/fill` lays: blocks as `Block`, each with the way it faces when it turns
    /// (`oak_stairs@east`), a mix of them between commas (`stone,cobblestone`), or `air`.
    Material,
    /// The kind of a mob, such as `sheep`, one that `/summon` puts in the world.
    Mob,
    /// An effect of `/effect`, such as `night_vision`, or `clear`.
    Effect,
    /// An enchantment of `/enchant`, such as `bow_power`.
    Enchantment,
    /// What `/kill` takes away: one of these words, the kind of a mob, or the id of one.
    Victims(&'static [&'static str]),
    /// What `/clear` takes from a player: an item as `Item`, or `all`.
    AllOrItem,
    /// One of these words, or the number the usage names: a moment of `/time`, as a word or an
    /// hour.
    WordOr(&'static [&'static str], &'static str),
    /// The rest of the line, which may not be left out: the text of `/title`. It is the last
    /// argument of its command.
    Text,
    /// This argument, which may be left out with all those after it, or before one of them that is
    /// a word (`CommandSyntax::args_from`).
    Optional(&'static Arg),
}

/// What `/kill` takes away but for the mobs of a kind (`Arg::Victims`): every mob that is nobody's,
/// the hostile ones, the animals, or the items on the ground.
pub const VICTIMS: [&str; 4] = ["all", "hostiles", "animals", "items"];

/// The names of the moments of the day `/time set` takes, with their hours.
pub const MOMENTS: [(&str, f32); 6] = [
    ("dawn", 6.0),
    ("day", 12.0),
    ("noon", 12.0),
    ("dusk", 18.0),
    ("night", 0.0),
    ("midnight", 0.0),
];

/// The names of `MOMENTS`.
const MOMENT_NAMES: [&str; MOMENTS.len()] = {
    let mut names = [""; MOMENTS.len()];
    let mut at = 0;
    while at < names.len() {
        names[at] = MOMENTS[at].0;
        at += 1;
    }
    names
};

/// The ways `/stack` repeats a box.
pub const WAYS: [&str; 6] = ["north", "south", "east", "west", "up", "down"];

/// What a mob of `/summon` may be, in any order: a young one, one tamed to its author, one that
/// stays where it stands.
pub const MOB_TRAITS: [&str; 3] = ["baby", "tame", "still"];

/// The kinds of mobs `/summon` puts in the world: not the arrows and their like, nor the bosses
/// and the giants, which come their own way.
pub fn may_summon(kind: MobKind) -> bool {
    !kind.is_projectile() && !kind.is_boss() && !kind.is_giant() && !kind.is_orb()
}

/// The names of the mobs of `/summon`, as `MobKind::named` reads them.
pub fn summoned_mobs() -> impl Iterator<Item = String> {
    (0..)
        .map_while(MobKind::from_index)
        .filter(|kind| may_summon(*kind))
        .map(MobKind::name)
}

/// How a command names what the game names `name`, `Angler's Luck` or `NightVision`: its words in
/// lowercase, joined by `_` (`anglers_luck`, `night_vision`).
fn word_of(name: &str) -> String {
    let mut word = String::new();
    for c in name.chars().filter(|c| *c != '\'') {
        if c == ' ' || (c.is_ascii_uppercase() && word.ends_with(|c: char| c.is_ascii_lowercase()))
        {
            word.push('_');
        }
        if c != ' ' {
            word.push(c.to_ascii_lowercase());
        }
    }
    word
}

/// How `/enchant` names `enchantment`.
pub fn enchantment_name(enchantment: Enchantment) -> String {
    word_of(enchantment.name())
}

/// The enchantment `/enchant` names `word`.
pub fn enchantment_named(word: &str) -> Option<Enchantment> {
    Enchantment::ALL
        .into_iter()
        .find(|enchantment| enchantment_name(*enchantment) == word)
}

/// How `/effect` names `effect`.
pub fn effect_name(effect: EffectKind) -> String {
    word_of(&format!("{effect:?}"))
}

/// The effect `/effect` names `word`.
pub fn effect_named(word: &str) -> Option<EffectKind> {
    EffectKind::ALL
        .into_iter()
        .find(|effect| effect_name(*effect) == word)
}

/// The blocks `word` names as `Arg::Material` writes them, none for `air`; or what is wrong.
pub fn material_named(word: &str) -> Result<Material, String> {
    if word == "air" {
        return Ok(Material::air());
    }
    let blocks = word
        .split(',')
        .map(|name| {
            let block = block_of_name(name).map_err(|_| format!("Unknown block: {name}"))?;
            match may_put(&block) {
                true => Ok(block),
                false => Err(format!("An edit cannot lay {name}")),
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    match blocks.len() <= MAX_MATERIAL_BLOCKS {
        true => Ok(Material(blocks)),
        false => Err(format!("A mix has at most {MAX_MATERIAL_BLOCKS} blocks")),
    }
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
            Arg::Coordinate(axis) | Arg::Amount(axis) => format!("<{axis}>"),
            Arg::Player => "<player>".into(),
            Arg::Destination => "<x|player>".into(),
            Arg::Reason => "[reason]".into(),
            Arg::Why => "<reason>".into(),
            Arg::Message => "[message]".into(),
            Arg::Address => "<host:port>".into(),
            Arg::Name => "<name>".into(),
            Arg::Cosmetic => "<cosmetic>".into(),
            Arg::Size => "[size]".into(),
            Arg::Block | Arg::Material => "<block>".into(),
            Arg::Mob => "<mob>".into(),
            Arg::Effect => "<effect|clear>".into(),
            Arg::Enchantment => "<enchantment>".into(),
            Arg::Victims(words) => format!("<{}|mob|id>", words.join("|")),
            Arg::AllOrItem => "<all|item>".into(),
            Arg::WordOr([], number) => format!("<{number}>"),
            Arg::WordOr(words, number) => format!("<{}|{number}>", words.join("|")),
            Arg::Text => "<text>".into(),
            Arg::Optional(arg) => {
                let shown = arg.placeholder();
                let inner = shown.strip_prefix('<').and_then(|s| s.strip_suffix('>'));
                format!("[{}]", inner.unwrap_or(&shown))
            }
        }
    }

    /// Whether the argument is the name of a player, which may hold spaces between quotes.
    fn names_player(&self) -> bool {
        match self {
            Arg::Player | Arg::Destination => true,
            Arg::Optional(arg) => arg.names_player(),
            _ => false,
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
            Arg::AllOrItem => std::iter::once("all".to_string())
                .chain(ItemId::all().map(|item| item.name()))
                .collect(),
            Arg::Mob => summoned_mobs().collect(),
            Arg::Victims(words) => words
                .iter()
                .map(|word| word.to_string())
                .chain(summoned_mobs())
                .collect(),
            Arg::WordOr(words, _) => words.iter().map(|word| word.to_string()).collect(),
            Arg::Effect => std::iter::once("clear".to_string())
                .chain(EffectKind::ALL.map(effect_name))
                .collect(),
            Arg::Enchantment => Enchantment::ALL.map(enchantment_name).to_vec(),
            Arg::Optional(arg) => arg.values(mods),
            Arg::Block | Arg::Material => std::iter::once("air".to_string())
                .chain(
                    BlockId::all()
                        .filter_map(|block| block.name())
                        .map(str::to_string),
                )
                .collect(),
            Arg::Count
            | Arg::Number
            | Arg::Amount(_)
            | Arg::Coordinate(_)
            | Arg::Player
            | Arg::Destination
            | Arg::Reason
            | Arg::Why
            | Arg::Message
            | Arg::Address
            | Arg::Name
            | Arg::Text
            | Arg::Size => Vec::new(),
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
            Arg::Block => word == "air" || BlockId::from_name(word).is_some(),
            Arg::Material => material_named(word).is_ok(),
            Arg::AllOrItem => word == "all" || ItemId::from_name(word).is_some(),
            Arg::Mob => MobKind::named(word).is_some_and(may_summon),
            Arg::Victims(words) => {
                words.contains(&word)
                    || MobKind::named(word).is_some()
                    || word.parse::<MobId>().is_ok()
            }
            Arg::WordOr(words, _) => {
                words.contains(&word)
                    || word
                        .parse::<f32>()
                        .is_ok_and(|number| number.is_finite() && number >= 0.0)
            }
            Arg::Effect => word == "clear" || effect_named(word).is_some(),
            Arg::Enchantment => enchantment_named(word).is_some(),
            Arg::Optional(arg) => arg.accepts(word, mods),
            Arg::Count | Arg::Number | Arg::Amount(_) => {
                word.parse::<u32>().is_ok_and(|count| count > 0)
            }
            Arg::Coordinate(_) => Coordinate::parse(word).is_some(),
            Arg::Size => word
                .parse::<f32>()
                .is_ok_and(|size| size.is_finite() && size > 0.0),
            Arg::Address => rustcraft_protocol::normalize_address(word).is_some(),
            Arg::Cosmetic => {
                rustcraft_protocol::cosmetics::cosmetic_of(word).is_some()
                    || CosmeticKind::parse(word).is_some()
            }
            // a biome of a mod is checked by the server
            Arg::Biome
            | Arg::Player
            | Arg::Destination
            | Arg::Reason
            | Arg::Why
            | Arg::Message
            | Arg::Text
            | Arg::Name => true,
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

    /// The places of the arguments that the word after `index` others may be: the next one, and
    /// when it may be left out, those after it that are one of a few words, up to the first that
    /// is needed (`/fill ... stone empty`, which names no shape).
    fn args_from(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        let optional = |at: &usize| matches!(self.args[*at], Arg::Optional(_));
        let may_skip = self.args.get(index).is_some() && optional(&index);
        let after = (index + 1..self.args.len())
            .take_while(move |at| may_skip && optional(at))
            .filter(|at| matches!(self.args[*at], Arg::Optional(Arg::Word(_))));
        std::iter::once(index).chain(after)
    }

    /// The answer of the server to a wrong `word` for `arg`.
    fn error(&self, arg: &Arg, word: &str) -> String {
        match arg {
            Arg::Word(_) | Arg::Place(_) | Arg::Victims(_) | Arg::WordOr(..) => {
                format!("Usage: {}", self.usage())
            }
            Arg::Item | Arg::AllOrItem => format!("Unknown item: {word}"),
            Arg::Block => format!("Unknown block: {word}"),
            Arg::Material => material_named(word).err().unwrap_or_default(),
            Arg::Mob => format!("Unknown mob: {word}"),
            Arg::Effect => format!("Unknown effect: {word}"),
            Arg::Enchantment => format!("Unknown enchantment: {word}"),
            Arg::Optional(arg) => self.error(arg, word),
            Arg::Count => format!("Invalid count: {word}"),
            Arg::Number => format!("Invalid number: {word}"),
            Arg::Amount(name) => format!("Invalid {name}: {word}"),
            Arg::Coordinate(_) => format!("Invalid coordinate: {word}"),
            Arg::Biome => format!("Unknown biome: {word}"),
            Arg::Address => format!("Invalid address: {word}"),
            Arg::Size => format!("Invalid size: {word}"),
            Arg::Player
            | Arg::Destination
            | Arg::Reason
            | Arg::Why
            | Arg::Message
            | Arg::Text
            | Arg::Name
            | Arg::Cosmetic => {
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
        name: "agent",
        args: &[Arg::Word(&["on", "off"])],
    },
    CommandSyntax {
        name: "ban",
        args: &[Arg::Player, Arg::Reason],
    },
    CommandSyntax {
        name: "blueprint",
        // `/blueprint load` stops after its name, `list` after its first word
        args: &[
            Arg::Word(&["save", "load", "list"]),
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
        name: "claude",
        args: &[Arg::Message],
    },
    CommandSyntax {
        name: "clear",
        args: &[Arg::AllOrItem, Arg::Optional(&Arg::Player)],
    },
    CommandSyntax {
        name: "copy",
        args: box_then![],
    },
    CommandSyntax {
        name: "cut",
        args: box_then![],
    },
    CommandSyntax {
        name: "deop",
        args: &[Arg::Player],
    },
    CommandSyntax {
        name: "difficulty",
        args: &[Arg::Word(&crate::world::hostiles::Difficulty::NAMES)],
    },
    CommandSyntax {
        name: "disaster",
        // `/disaster stop` and `list` stop after their first word
        args: &[
            Arg::Word(&["tornado", "eruption", "tsunami", "stop", "list"]),
            Arg::Amount("power"),
            Arg::Amount("distance"),
            Arg::Amount("seconds"),
        ],
    },
    CommandSyntax {
        name: "effect",
        // `/effect clear` takes the name of a player only
        args: &[
            Arg::Effect,
            Arg::Optional(&Arg::Amount("seconds")),
            Arg::Optional(&Arg::Amount("level")),
            Arg::Optional(&Arg::Player),
        ],
    },
    CommandSyntax {
        name: "enchant",
        args: &[Arg::Enchantment, Arg::Optional(&Arg::Amount("level"))],
    },
    CommandSyntax {
        name: "explode",
        args: &[
            Arg::Coordinate("x"),
            Arg::Coordinate("y"),
            Arg::Coordinate("z"),
            Arg::Optional(&Arg::Amount("power")),
        ],
    },
    CommandSyntax {
        name: "fill",
        // the kind of fill, the shape and the cells that may change, in any order
        args: box_then![
            Arg::Material,
            Arg::Optional(&Arg::Word(&Fill::NAMES)),
            Arg::Optional(&Arg::Word(&Shape::NAMES)),
            Arg::Optional(&Arg::Word(&Mask::NAMES))
        ],
    },
    CommandSyntax {
        name: "find",
        args: &[Arg::Block, Arg::Optional(&Arg::Amount("radius"))],
    },
    CommandSyntax {
        name: "gamemode",
        args: &[Arg::Word(&crate::players::game_mode::GameMode::NAMES)],
    },
    CommandSyntax {
        name: "gamerule",
        // a switch takes true or false, `combat` a style (`CombatStyle::NAMES`)
        args: &[
            Arg::Word(&crate::world::WorldRules::COMMAND_NAMES),
            Arg::Word(&["true", "false", "classic", "crossed"]),
        ],
    },
    CommandSyntax {
        name: "giant",
        args: &[Arg::Word(&crate::world::giants::GIANT_WORDS), Arg::Size],
    },
    CommandSyntax {
        name: "give",
        args: &[Arg::Item, Arg::Count, Arg::Optional(&Arg::Player)],
    },
    CommandSyntax {
        name: "heal",
        args: &[Arg::Optional(&Arg::Player)],
    },
    CommandSyntax {
        name: "kick",
        args: &[Arg::Player, Arg::Reason],
    },
    CommandSyntax {
        name: "kill",
        args: &[
            Arg::Victims(&VICTIMS),
            Arg::Optional(&Arg::Amount("radius")),
            Arg::Optional(&Arg::Word(&["tame"])),
        ],
    },
    CommandSyntax {
        name: "lightning",
        args: &[Arg::Coordinate("x"), Arg::Coordinate("z")],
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
        name: "modules",
        args: &[],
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
        name: "packs",
        args: &[],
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
        name: "paste",
        // the corner of the lowest coordinates, then the turn clockwise seen from above
        args: &[
            Arg::Coordinate("x"),
            Arg::Coordinate("y"),
            Arg::Coordinate("z"),
            Arg::Optional(&Arg::Word(&["0", "90", "180", "270"])),
            Arg::Optional(&Arg::Word(&["keep_air", "skip_air"])),
        ],
    },
    CommandSyntax {
        name: "profile",
        args: &[],
    },
    CommandSyntax {
        name: "redo",
        args: &[],
    },
    CommandSyntax {
        name: "reload",
        args: &[],
    },
    CommandSyntax {
        name: "replace",
        args: box_then![Arg::Block, Arg::Material],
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
        name: "seed",
        args: &[],
    },
    CommandSyntax {
        name: "setblock",
        args: &[
            Arg::Coordinate("x"),
            Arg::Coordinate("y"),
            Arg::Coordinate("z"),
            Arg::Material,
        ],
    },
    CommandSyntax {
        name: "soiree",
        args: &[Arg::Word(&["vote", "stop"]), Arg::Number],
    },
    CommandSyntax {
        name: "sound",
        args: &[Arg::Name, Arg::Optional(&Arg::WordOr(&[], "volume"))],
    },
    CommandSyntax {
        name: "spawnpoint",
        args: &[
            Arg::Optional(&Arg::Coordinate("x")),
            Arg::Optional(&Arg::Coordinate("y")),
            Arg::Optional(&Arg::Coordinate("z")),
        ],
    },
    CommandSyntax {
        name: "spectator",
        args: &[],
    },
    CommandSyntax {
        name: "stack",
        args: box_then![Arg::Word(&WAYS), Arg::Count],
    },
    CommandSyntax {
        name: "summon",
        args: &[
            Arg::Mob,
            Arg::Optional(&Arg::Count),
            Arg::Optional(&Arg::Coordinate("x")),
            Arg::Optional(&Arg::Coordinate("y")),
            Arg::Optional(&Arg::Coordinate("z")),
            Arg::Optional(&Arg::Word(&MOB_TRAITS)),
            Arg::Optional(&Arg::Word(&MOB_TRAITS)),
        ],
    },
    CommandSyntax {
        name: "time",
        args: &[
            Arg::Word(&["set", "add"]),
            Arg::WordOr(&MOMENT_NAMES, "hours"),
        ],
    },
    CommandSyntax {
        name: "title",
        args: &[Arg::Text],
    },
    CommandSyntax {
        name: "tp",
        // `/tp <player>` stops after its first word
        args: &[Arg::Destination, Arg::Coordinate("y"), Arg::Coordinate("z")],
    },
    CommandSyntax {
        name: "transfer",
        args: &[Arg::Player, Arg::Address],
    },
    CommandSyntax {
        name: "undo",
        args: &[],
    },
    CommandSyntax {
        name: "vehicle",
        args: &[
            Arg::Word(&["spawn", "save", "anchor", "remove", "list"]),
            Arg::Name,
        ],
    },
    CommandSyntax {
        name: "weather",
        args: &[
            Arg::Word(&crate::world::WeatherKind::NAMES),
            Arg::Optional(&Arg::Amount("seconds")),
        ],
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

/// An argument of a command of a mod, read from its usage (`/play <floor|course>`): how the usage
/// shows it, and the values to suggest for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModArg {
    pub placeholder: String,
    pub values: Vec<String>,
}

/// The widest range of numbers of a usage (`<0-4|auto>`) whose numbers are suggested.
const MAX_RANGE: u32 = 16;

/// The words of `usage`, split on the spaces outside `<...>` and `[...]`: `[<course 0-80>|month]`
/// is one word.
fn usage_words(usage: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    for (at, c) in usage.char_indices() {
        match c {
            '<' | '[' => depth += 1,
            '>' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if c.is_whitespace() && depth == 0 {
            if let Some(from) = start.take() {
                words.push(&usage[from..at]);
            }
        } else if start.is_none() {
            start = Some(at);
        }
    }
    if let Some(from) = start {
        words.push(&usage[from..]);
    }
    words
}

/// The parts of `inner` split on the `|` outside `<...>` and `[...]`.
fn alternatives(inner: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut from = 0;
    for (at, c) in inner.char_indices() {
        match c {
            '<' | '[' => depth += 1,
            '>' | ']' => depth = depth.saturating_sub(1),
            '|' if depth == 0 => {
                parts.push(&inner[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[from..]);
    parts
}

/// The values a word of a usage stands for: itself when it is a bare word (`buy`), the words of
/// its choices between `<>` or `[]` (`<floor|course>`), each number of a short range (`0-4`),
/// and none for a name of a value (`<offer>`, `[choice]`) or a choice that is one
/// (`<course 0-80>`).
fn usage_values(word: &str) -> Vec<String> {
    let inner = word
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
        .or_else(|| {
            word.strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
        });
    let Some(inner) = inner else {
        return vec![word.to_string()];
    };
    let choices = alternatives(inner);
    if choices.len() < 2 {
        // a name, such as `<offer>`; but a range alone is its numbers
        return range(inner).unwrap_or_default();
    }
    let mut values = Vec::new();
    for choice in choices {
        if let Some(numbers) = range(choice) {
            values.extend(numbers);
        } else if !choice.is_empty()
            && choice
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.'))
        {
            values.push(choice.to_lowercase());
        }
    }
    values
}

/// The numbers of `a-b`, when it is a range of at most `MAX_RANGE` numbers.
fn range(word: &str) -> Option<Vec<String>> {
    let (low, high) = word.split_once('-')?;
    let (low, high) = (low.parse::<u32>().ok()?, high.parse::<u32>().ok()?);
    (low <= high && high - low < MAX_RANGE).then(|| (low..=high).map(|n| n.to_string()).collect())
}

/// The arguments of a command of a mod, read from its usage: `/play <floor|course>` has one,
/// whose values are `floor` and `course`. The first word, the command, is not one.
pub fn mod_args(usage: &str) -> Vec<ModArg> {
    usage_words(usage)
        .into_iter()
        .skip(1)
        .map(|word| ModArg {
            placeholder: word.to_string(),
            values: usage_values(word),
        })
        .collect()
}

impl ModNames {
    /// The usage of the command of a mod `name`, word by word, and its arguments; only its name
    /// when it registered no usage.
    fn mod_usage(&self, name: &str) -> (Vec<String>, Vec<ModArg>) {
        let args = self
            .usages
            .get(name)
            .map_or_else(Vec::new, |usage| mod_args(usage));
        let words = std::iter::once(format!("/{name}"))
            .chain(args.iter().map(|arg| arg.placeholder.clone()))
            .collect();
        (words, args)
    }
}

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
/// command. `mods` is what the mods of the server add: commands, whose arguments are suggested
/// from their usage and never refused (the mod checks them), and places of `/locate`.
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
            .chain(mod_commands.iter().map(|name| {
                let (words, _) = mods.mod_usage(name);
                (name.clone(), words[1..].join(" "))
            }));
        completion.suggestions = suggest(word, names);
        // every command but one typed in full takes arguments
        completion.more = find(word).is_none_or(|command| !command.args.is_empty());
        if let Some(command) = find(word) {
            completion.usage = command.usage_words();
            completion.current = Some(0);
        } else if mod_commands.iter().any(|name| name == word) {
            let (words, args) = mods.mod_usage(word);
            completion.usage = words;
            completion.current = Some(0);
            completion.more = !args.is_empty();
        } else if completion.suggestions.is_empty() && !word.is_empty() {
            completion.error = Some(format!("Unknown command: /{word}"));
        }
        return Some(completion);
    };
    let Some(command) = find(name) else {
        if mod_commands.iter().any(|mod_command| mod_command == name) {
            let (words, args) = mods.mod_usage(name);
            completion.usage = words;
            let index = typed_args.len();
            if let Some(arg) = args.get(index) {
                completion.current = Some(index + 1);
                completion.more = index + 1 < args.len();
                completion.suggestions = suggest(
                    word,
                    arg.values
                        .iter()
                        .map(|value| (value.clone(), String::new())),
                );
            }
        } else {
            completion.error = Some(format!("Unknown command: /{name}"));
        }
        return Some(completion);
    };
    completion.usage = command.usage_words();
    // a name between quotes may hold spaces: its words are not arguments
    if command.args.iter().any(Arg::names_player) && typed.contains('"') {
        return Some(completion);
    }
    // a reason takes every word left
    let takes_the_rest = matches!(
        command.args.last(),
        Some(Arg::Reason | Arg::Why | Arg::Message | Arg::Text)
    );
    let mut index = 0;
    for typed in typed_args {
        let Some(arg) = command.args.get(index) else {
            index += 1;
            continue;
        };
        let Some(read) = command
            .args_from(index)
            .find(|at| command.args[*at].accepts(typed, mods))
        else {
            completion.error = Some(command.error(arg, typed));
            return Some(completion);
        };
        index = read + 1;
        if takes_the_rest {
            index = index.min(command.args.len() - 1);
        }
    }
    let Some(arg) = command.args.get(index) else {
        if !word.is_empty() {
            completion.error = Some(format!("Usage: {}", command.usage()));
        }
        return Some(completion);
    };
    // the words of those left out are suggested with its own
    let choices: Vec<usize> = command.args_from(index).collect();
    let mut values: Vec<(String, String)> = Vec::new();
    for value in choices.iter().flat_map(|at| command.args[*at].values(mods)) {
        if !values.iter().any(|(known, _)| *known == value) || choices.len() == 1 {
            values.push((value, String::new()));
        }
    }
    let read = choices
        .into_iter()
        .find(|at| !word.is_empty() && command.args[*at].accepts(word, mods));
    let index = read.unwrap_or(index);
    completion.current = Some(index + 1);
    completion.more = index + 1 < command.args.len();
    // the last block of a mix is the one typed
    let mut typing = word;
    if let (Arg::Material, Some((mix, last))) = (arg, word.rsplit_once(',')) {
        completion.word_start += mix.len() + 1;
        typing = last;
    }
    completion.suggestions = suggest(typing, values);
    if completion.suggestions.is_empty() && !word.is_empty() && read.is_none() {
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
    use crate::players::game_mode::GameMode;
    use crate::world::hostiles::Difficulty;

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
        // every command, in alphabetical order, however many there are
        let mut names: Vec<&str> = COMMANDS.iter().map(|command| command.name).collect();
        names.sort_unstable();
        assert_eq!(texts(&completion), names);
        let detail = |name| {
            let suggestion = completion.suggestions.iter().find(|s| s.text == name);
            suggestion.unwrap().detail.as_str()
        };
        // each with the arguments of its usage
        for command in COMMANDS {
            assert_eq!(
                detail(command.name),
                command.usage_words()[1..].join(" "),
                "{}",
                command.name
            );
        }
        // how the arguments are written
        assert_eq!(detail("ban"), "<player> [reason]");
        assert_eq!(detail("party"), "<invite|accept|leave|kick|list> <player>");
        assert_eq!(detail("give"), "<item> <count> [player]");
        assert_eq!(detail("list"), "");
        assert_eq!(detail("report"), "<player> <reason>");
        assert_eq!(detail("tp"), "<x|player> <y> <z>");
        // the lists the game knows are those of the usage, each name in it
        let names_of = |name| {
            let detail = detail(name);
            let list = detail.split_whitespace().next().unwrap();
            list.trim_matches(['<', '>']).split('|').collect::<Vec<_>>()
        };
        assert_eq!(
            names_of("gamerule"),
            crate::world::WorldRules::COMMAND_NAMES
        );
        assert_eq!(names_of("difficulty"), Difficulty::NAMES);
        assert_eq!(names_of("gamemode"), GameMode::NAMES);
        assert_eq!(names_of("weather"), crate::world::WeatherKind::NAMES);
        for name in crate::world::WorldRules::NAMES {
            assert!(detail("gamerule").contains(name), "{name}");
        }
        assert!(detail("gamerule").ends_with(" <true|false|classic|crossed>"));
        for style in crate::world::CombatStyle::NAMES {
            assert!(detail("gamerule").contains(style), "{style}");
        }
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
        let locate = find("locate").unwrap();
        assert_eq!(completion.usage, locate.usage_words());
        assert_eq!(completion.usage[2], "<biome>");
        assert_eq!(completion.current, Some(2));
        // the biome of a mod of the server, which only the server knows
        let completion = complete("/locate biome mymod:mangrove", &ModNames::default()).unwrap();
        assert_eq!(completion.error, None);
        let completion = complete("/locate jungle", &ModNames::default()).unwrap();
        assert_eq!(completion.error, Some(format!("Usage: {}", locate.usage())));
        assert!(locate.usage().starts_with("/locate <biome|village|"));
    }

    #[test]
    fn the_name_of_a_command_is_completed_from_its_start() {
        let completion = complete("/tim", &ModNames::default()).unwrap();
        assert_eq!(texts(&completion), ["time"]);
        assert_eq!(completion.suggestions[0].matched, 0..3);
        // typed in full, it is not suggested again, and its usage shows
        let completion = complete("/time", &ModNames::default()).unwrap();
        assert!(completion.suggestions.is_empty());
        assert_eq!(completion.usage, find("time").unwrap().usage_words());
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
        // first, as its name starts with the word
        assert_eq!(
            texts(&complete("/to", &mods).unwrap()).first(),
            Some(&"tower")
        );
        let completion = complete("/tower", &mods).unwrap();
        assert_eq!(completion.error, None);
        assert_eq!(completion.usage, ["/tower"]);
        let completion = complete("/tower 12 high", &mods).unwrap();
        assert_eq!(completion.error, None);
        assert_eq!(completion.usage, ["/tower"]);
    }

    #[test]
    fn the_arguments_of_a_command_of_a_mod_come_from_its_usage() {
        let mods = ModNames {
            commands: vec![
                "buy".to_string(),
                "crystal".to_string(),
                "play".to_string(),
                "skyway".to_string(),
            ],
            usages: BTreeMap::from([
                ("buy".to_string(), "/buy <offer>".to_string()),
                ("crystal".to_string(), "/crystal <0-4|auto>".to_string()),
                (
                    "play".to_string(),
                    "/play <floor|course|bedwars>".to_string(),
                ),
                (
                    "skyway".to_string(),
                    "/skyway [<course 0-80>|month]".to_string(),
                ),
            ]),
            ..ModNames::default()
        };
        // the name, with its arguments beside it
        let names = complete("/pl", &mods).unwrap();
        assert_eq!(names.suggestions[0].text, "play");
        assert_eq!(names.suggestions[0].detail, "<floor|course|bedwars>");
        let completion = complete("/play", &mods).unwrap();
        assert_eq!(completion.usage, ["/play", "<floor|course|bedwars>"]);
        assert!(completion.more);
        // the games, and those that match the word
        let completion = complete("/play ", &mods).unwrap();
        assert_eq!(texts(&completion), ["bedwars", "course", "floor"]);
        assert_eq!(completion.current, Some(1));
        assert!(!completion.more);
        assert_eq!(texts(&complete("/play c", &mods).unwrap()), ["course"]);
        // a word of no value is left to the mod
        assert_eq!(complete("/play golf", &mods).unwrap().error, None);
        // a range is its numbers, a name or a choice that is one none
        assert_eq!(
            texts(&complete("/crystal ", &mods).unwrap()),
            ["0", "1", "2", "3", "4", "auto"]
        );
        assert!(texts(&complete("/buy ", &mods).unwrap()).is_empty());
        assert_eq!(texts(&complete("/skyway ", &mods).unwrap()), ["month"]);
        assert_eq!(
            complete("/skyway ", &mods).unwrap().usage,
            ["/skyway", "[<course 0-80>|month]"]
        );
        // past its arguments, nothing
        let completion = complete("/play floor x", &mods).unwrap();
        assert!(completion.suggestions.is_empty());
        assert_eq!(completion.error, None);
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
    fn tp_takes_three_coordinates_each_a_number_or_an_offset_or_a_player() {
        let completion = complete("/tp 12 ~ ~-3.5", &ModNames::default()).unwrap();
        assert_eq!(completion.error, None);
        assert_eq!(completion.usage, ["/tp", "<x|player>", "<y>", "<z>"]);
        let completion = complete("/tp 12 up", &ModNames::default()).unwrap();
        assert_eq!(completion.error.as_deref(), Some("Invalid coordinate: up"));
        // or a player, whose name is no coordinate, between quotes when it has spaces
        for player in ["/tp Alice", r#"/tp "Bad Guy" "#] {
            let completion = complete(player, &ModNames::default()).unwrap();
            assert_eq!(completion.error, None, "{player}");
        }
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
        assert_eq!(texts(&completion), ["add", "set"]);
        assert_eq!(completion.current, Some(1));
        assert!(completion.more);

        let completion = complete("/time set ni", &ModNames::default()).unwrap();
        assert_eq!(completion.word_start, 10);
        assert_eq!(texts(&completion)[0], "night");
        assert_eq!(completion.current, Some(2));
        assert!(!completion.more);
    }

    #[test]
    fn items_that_start_with_the_word_come_before_those_that_contain_it() {
        // the order is checked on the items of the base content, whatever the packs add
        let base =
            crate::content::Content::load(&crate::content::folder(&crate::paths::source_assets()))
                .unwrap();
        let of_base = |completion: &Completion| -> Vec<String> {
            texts(completion)
                .into_iter()
                .filter(|text| base.item_names.iter().any(|name| name == text))
                .map(str::to_owned)
                .collect()
        };
        // those of the base's names that start with the word, in alphabetical order, then those
        // that contain it, whatever items the files hold
        let expected = |word: &str| -> Vec<String> {
            let mut names: Vec<&String> = base
                .item_names
                .iter()
                .filter(|name| name.contains(word))
                .collect();
            names.sort_by_key(|name| (!name.starts_with(word), name.as_str()));
            names.into_iter().cloned().collect()
        };
        let completion = complete("/give LOG", &ModNames::default()).unwrap();
        assert_eq!(of_base(&completion), expected("log"));
        assert!(of_base(&completion).contains(&"oak_log".to_string()));
        // a pack's item may come first (the Abyss's `abyss_leaning_log`): the first of the base's
        let first = completion
            .suggestions
            .iter()
            .find(|suggestion| suggestion.text == "acacia_log")
            .unwrap();
        assert_eq!(first.matched, 7..10);
        assert_eq!(
            of_base(&complete("/give s", &ModNames::default()).unwrap()),
            expected("s")
        );
        // `stone` is a value, the stone tools start with it, and `cobblestone` contains it
        let stone = of_base(&complete("/give stone", &ModNames::default()).unwrap());
        assert_eq!(stone, expected("stone"));
        assert_eq!(stone[0], "stone");
        let at = |name: &str| stone.iter().position(|n| n == name).unwrap();
        assert!(at("stone_axe") < at("cobblestone"));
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
    fn the_words_of_the_arguments_left_out_are_suggested_too() {
        let typed = |line: &str| complete(line, &ModNames::default()).unwrap();
        let after_the_block = typed("/fill 0 0 0 1 1 1 stone ");
        let suggested = texts(&after_the_block);
        for word in Fill::NAMES.iter().chain(&Shape::NAMES).chain(&Mask::NAMES) {
            assert!(suggested.contains(word), "{word} in {suggested:?}");
        }
        // once the shape is named, its fill is past
        let after_the_shape = typed("/fill 0 0 0 1 1 1 stone sphere ");
        let mut masks = Mask::NAMES.to_vec();
        masks.sort_unstable();
        assert_eq!(texts(&after_the_shape), masks);
        assert!(typed("/fill 0 0 0 1 1 1 stone sphere hollow")
            .error
            .is_some());
        // a word that is needed is not jumped over
        assert!(typed("/summon baby").error.is_some());
        assert!(typed("/effect swiftness Ada").error.is_some());
    }

    #[test]
    fn a_count_is_not_suggested_but_its_place_is_shown() {
        let completion = complete("/give dirt ", &ModNames::default()).unwrap();
        assert!(completion.suggestions.is_empty());
        assert_eq!(completion.usage, find("give").unwrap().usage_words());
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
        let usage = format!("Usage: {}", find("time").unwrap().usage());
        let usage = Some(usage.as_str());
        assert_eq!(error("/time stop").as_deref(), usage);
        assert_eq!(error("/time set teatime").as_deref(), usage);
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
            Some(format!("Usage: {}", find("weather").unwrap().usage()).as_str())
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
