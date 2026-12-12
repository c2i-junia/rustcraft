//! The chat commands: a chat message that starts with `/` is run by the server for its author,
//! who alone gets the answer, instead of being relayed.

use bevy::math::{IVec3, Vec3, Vec3Swizzles};
use rustcraft_protocol::api::{PartyCommand, WorkshopAction};
use rustcraft_protocol::cosmetics::CosmeticKind;
use shared::commands::Coordinate;
use shared::content::{DiscoveredPack, PackCategory};
use shared::features::OFFICIAL_MODULES;
use shared::players::game_mode::GameMode;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::hostiles::Difficulty;
use shared::world::{ItemId, ItemStack, WeatherKind};
use shared::ActiveFeatures;
use shared::{DAY_DURATION_IN_TICKS, MAX_INVENTORY_SLOTS, MIDNIGHT_IN_DAY, TICKS_PER_SECOND};

use crate::init::ServerTime;
use crate::network::names;
use crate::network::permissions::{Admin, WhitelistAction};
use crate::network::world_commands::{self, WorldCommand};
use crate::world::generation::caverns::CaveBiome;
use crate::world::generation::dungeon::DungeonKind;
use crate::world::orders::OrdersAction;
use crate::world::weather::ServerWeather;

/// The author of the answers to a command.
pub const SERVER_AUTHOR: &str = "Server";

/// The answer to a command written wrong: its usage, as the chat shows it while it is typed
/// (`shared::commands::COMMANDS`), so that the lists it names (the rules of `/gamerule`, the
/// weathers...) are those of the game.
pub(super) fn usage(name: &str) -> String {
    let command = shared::commands::COMMANDS
        .iter()
        .find(|command| command.name == name)
        .unwrap_or_else(|| panic!("/{name} has no syntax in shared::commands::COMMANDS"));
    format!("Usage: {}", command.usage())
}

/// Puts `player` in `mode`, keeping the mode it leaves for `/spectator` to give back. The
/// simulation lands a player that may no longer fly, and lifts a spectator.
fn set_game_mode(player: &mut Player, mode: GameMode) {
    if mode.is_spectator() && !player.game_mode.is_spectator() {
        player.mode_before_spectator = Some(player.game_mode);
    }
    player.game_mode = mode;
}

/// The most hours `/time add` adds: ten days.
const MOST_HOURS: f32 = 240.0;

/// The commands every player may run on a dedicated server; the others are the operators'.
/// `sign` is not typed by the player: the client sends it when a sign is written.
pub const OPEN_COMMANDS: &[&str] = &[
    "list", "sign", "orders", "report", "party", "night", "soiree", "profile", "workshop",
];

#[derive(Debug, PartialEq)]
pub enum Command {
    /// `/time set <day|night|...|hours>`: the next time the clock shows it, in hours from
    /// midnight, called as it was typed.
    SetTime { hour: f32, name: String },
    /// `/time add <hours>`
    AddTime(f32),
    /// `/give <item> <count> [player]`: to the author of the command when it names no one.
    Give {
        item: ItemId,
        count: u32,
        to: Option<String>,
    },
    /// `/gamemode <survival|creative|adventure|spectator>`: of the author of the command.
    SetGameMode(GameMode),
    /// `/spectator`: the author of the command becomes a spectator, or, a spectator, goes back
    /// to the mode it had before (`Player::mode_before_spectator`), or to creative.
    ToggleSpectator,
    /// `/gamerule <rule> [true|false]`: sets a rule of the world (`WorldRules`), or tells it.
    GameRule { name: String, value: Option<bool> },
    /// `/gamerule <rule> [word]` for a rule that holds one of a few words
    /// (`WorldRules::CHOICE_NAMES`, such as `combat classic`): sets it, or tells it.
    GameRuleChoice { name: String, value: Option<String> },
    /// `/weather <clear|rain|thunder> [seconds]`: for as long as it would last on its own when
    /// it says no time.
    SetWeather {
        kind: WeatherKind,
        seconds: Option<u32>,
    },
    /// `/disaster <tornado|eruption|tsunami> [power] [distance]`, `/disaster stop`,
    /// `/disaster list`: run by the director of the disasters, on its next world tick.
    Disaster(crate::world::disasters::Order),
    /// `/locate biome <biome>`, `/locate village` or `/locate` and a kind of dungeon: the nearest
    /// column of the biome, village or dungeon to the author of the command.
    Locate(Place),
    /// `/difficulty <peaceful|easy|normal|hard>`: of the world.
    SetDifficulty(Difficulty),
    /// `/list`: the players online.
    List,
    /// A command on who may do what (`permissions::Permissions::apply`).
    Admin(Admin),
    /// `/reload`: the content files are read again.
    Reload,
    /// `/packs`: the packs of the data folder, which of them the world has on, their versions,
    /// and the state of their mods.
    Packs,
    /// `/modules`: the official modules the world has on and off, and its experience.
    Modules,
    /// `/tp <x> <y> <z>`: the author of the command is taken there, its feet at `y`.
    Teleport([Coordinate; 3]),
    /// `/tp <player>`: the author of the command is taken where the player stands, in its
    /// gravity.
    TeleportToPlayer(String),
    /// `/orders [list]`, `/orders take <n>`, `/orders drop <n>`: the orders of the villages
    /// (`world::orders`), a command of every player.
    Orders(OrdersAction),
    /// `/transfer <player> <host:port>`: the player is sent to the server at `address`
    /// (`network::transfer`), written as `normalize_address` writes it.
    Transfer { name: String, address: String },
    /// `/report <player> <reason>`: on a server of the official network, the hub is told
    /// (`network::moderation`), a command of every player.
    Report { name: String, reason: String },
    /// `/party invite <player>`, `accept [player]`, `leave`, `kick <player>`, `list` (or none):
    /// on a server of the official network, the player's group, which the hub keeps
    /// (`network::party`), a command of every player.
    Party(PartyCommand),
    /// `/night` (or `/soiree`) starts a Game Night for the player's group, `/night vote <n>`
    /// votes for the next game, `/night stop` ends it: on a server of the official network, the
    /// hub keeps it (`network::party`), a command of every player.
    Night(PartyCommand),
    /// `/profile`: on a server of the official network, the player's progression, which the hub
    /// keeps, opens on its screen (`network::party`), a command of every player.
    Profile,
    /// `/savemap <name> <x1> <y1> <z1> <x2> <y2> <z2>`: the box between the two corners, both
    /// included, is written as the saved map `name` in `saved_maps/` of the game folder
    /// (`world::saved_map`), for a pack to ship in its `maps/`.
    SaveMap {
        name: String,
        corners: [[Coordinate; 3]; 2],
    },
    /// `/workshop`, `/workshop buy <cosmetic>`, `equip <cosmetic>`, `unequip <kind>`: on a server
    /// of the official network, the Workshop of the hub, which opens on its screen
    /// (`network::party`), a command of every player.
    Workshop(WorkshopAction),
    /// `/giant <titan|wyrm|behemoth> [size]`: a giant of that family in front of the author
    /// (`mob::giants::summon`), of its native size when none, the size brought within
    /// `shared::world::giants::SIZE_RANGE`.
    Giant {
        kind: shared::world::MobKind,
        size: Option<f32>,
    },
    /// `/giant kill`: the giant nearest to the author falls dead (`mob::giants::fell`), as one
    /// slain does, so that its fall and what it leaves are seen without its fight.
    KillGiant,
    /// `/vehicle spawn <name>`, `save <name>`, `anchor`, `remove`, `list`: the vehicles near
    /// the author (`crate::vehicles::command`).
    Vehicle(crate::vehicles::command::VehicleCommand),
    /// `/fill <x1> <y1> <z1> <x2> <y2> <z2> <block> [fill] [shape] [mask]`: the box between the
    /// two corners (relative to the author's feet where they say `~`), both included, filled
    /// with the block as `fill` and `shape` say, in the cells `mask` allows, an edit of the author
    /// (`crate::world_edit`).
    Fill {
        corners: [[Coordinate; 3]; 2],
        material: shared::world::world_edit::Material,
        fill: shared::world::world_edit::Fill,
        shape: shared::world::world_edit::Shape,
        mask: shared::world::world_edit::Mask,
    },
    /// A command on the mobs, the players or the blocks of the world (`world_commands`).
    World(WorldCommand),
    /// `/undo`: the last edit of the author is taken back (`crate::world_edit`).
    Undo,
    /// `/redo`: the last edit the author took back is done again.
    Redo,
    /// `/agent <on|off>`: opens the world to an agent on the computer of the solo player, or
    /// closes it (`crate::agent`).
    Agent(bool),
    /// `/claude <message>`: the message, as typed, to Claude Code on the computer of the solo
    /// player, which answers in the chat and acts through the agent bridge
    /// (`crate::agent::claude`). Empty for `/claude` alone, which opens the threads of Claude.
    Claude(String),
}

/// The answer to a player who may not run the command `name`, or `None` when the player may.
/// `known` tells whether the command exists, the base game's or a mod's: an unknown command is
/// answered as unknown, whoever types it. Every command but those of `OPEN_COMMANDS` is an
/// operator's, the commands of the mods included: they change the world.
pub fn refusal(name: &str, known: bool, is_operator: bool) -> Option<String> {
    (known && !is_operator && !OPEN_COMMANDS.contains(&name))
        .then(|| format!("You must be an operator to use /{name}"))
}

/// The answer to `/list`: the names of the players online, sorted.
pub fn list_players(mut names: Vec<&str>) -> String {
    names.sort_unstable();
    match names.len() {
        1 => format!("1 player online: {}", names[0]),
        count => format!("{count} players online: {}", names.join(", ")),
    }
}

/// The name of the player that starts `text`, and what follows it: one word, or anything between
/// quotes, as a name may hold spaces (`"Bad Guy"`; a quote of the name is typed `\"`). `None`
/// when there is no name.
fn player_name(text: &str) -> Option<(String, &str)> {
    let text = text.trim_start();
    let Some(quoted) = text.strip_prefix('"') else {
        let end = text.find(char::is_whitespace).unwrap_or(text.len());
        let (name, rest) = text.split_at(end);
        return (!name.is_empty()).then(|| (name.to_string(), rest));
    };
    let mut name = String::new();
    let mut chars = quoted.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => {
                let (name, rest) = (name.trim().to_string(), &quoted[at + 1..]);
                let ends = rest.is_empty() || rest.starts_with(char::is_whitespace);
                return (ends && !name.is_empty()).then_some((name, rest));
            }
            '\\' => name.push(chars.next()?.1),
            c => name.push(c),
        }
    }
    None
}

/// The name of the player that is all of `text`.
fn only_player(text: &str) -> Option<String> {
    player_name(text)
        .filter(|(_, rest)| rest.trim().is_empty())
        .map(|(name, _)| name)
}

/// The name of the player that starts `text`, and the reason that is the rest of it, if any.
fn player_and_reason(text: &str) -> Option<(String, Option<String>)> {
    let (name, rest) = player_name(text)?;
    let reason = rest.trim();
    Some((name, (!reason.is_empty()).then(|| reason.to_string())))
}

/// `line` without its first `count` words.
fn after_words(line: &str, count: usize) -> &str {
    let mut rest = line.trim_start();
    for _ in 0..count {
        rest = rest
            .split_once(char::is_whitespace)
            .map_or("", |(_, rest)| rest)
            .trim_start();
    }
    rest
}

/// What `/locate` looks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// A biome, by its key.
    Biome(String),
    Village,
    Dungeon(DungeonKind),
    /// The wreck of a ship on the sea floor.
    Wreck,
    /// A biome of the deep caves.
    Cave(CaveBiome),
}

/// The answer to `/locate place`, a place of a mod, which found it at `found` from `from`,
/// the block of the player who asked: worded as the game's.
pub fn mod_place_answer(place: &str, from: IVec3, found: Option<IVec3>) -> String {
    match found {
        Some(at) => {
            let distance = (at.xz() - from.xz()).as_vec2().length().round();
            format!(
                "The nearest {place} is at {} {} {}, {distance} blocks away",
                at.x, at.y, at.z
            )
        }
        None => format!("No {place} was found"),
    }
}

/// The command in `message`, without its `/`, or `None` when it is an ordinary message.
pub fn command_line(message: &str) -> Option<&str> {
    message.strip_prefix('/')
}

/// Reads a command line, without its `/`. The error is the answer for the player.
pub fn parse_command(line: &str) -> Result<Command, String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words[..] {
        ["time", "set", moment] => {
            let named = shared::commands::MOMENTS
                .into_iter()
                .find(|(name, _)| *name == moment);
            let hour = named.map(|(_, hour)| hour).or_else(|| {
                let hour = moment.parse::<f32>().ok()?;
                (0.0..=24.0).contains(&hour).then_some(hour)
            });
            hour.map(|hour| Command::SetTime {
                hour,
                name: moment.to_string(),
            })
            .ok_or_else(|| usage("time"))
        }
        ["time", "add", hours] => hours
            .parse::<f32>()
            .ok()
            .filter(|hours| (0.0..=MOST_HOURS).contains(hours))
            .map(Command::AddTime)
            .ok_or_else(|| usage("time")),
        ["time", ..] => Err(usage("time")),
        ["give", item, count, ref to @ ..] => {
            let item = names::item(item)?;
            let count = count
                .parse()
                .ok()
                .filter(|&count| count > 0)
                .ok_or_else(|| format!("Invalid count: {count}"))?;
            let to = match to.is_empty() {
                true => None,
                false => Some(only_player(after_words(line, 3)).ok_or_else(|| usage("give"))?),
            };
            Ok(Command::Give { item, count, to })
        }
        ["give", ..] => Err(usage("give")),
        ["giant", "kill"] => Ok(Command::KillGiant),
        ["giant", family] | ["giant", family, _] => {
            let kind = shared::world::giants::family(family).ok_or_else(|| usage("giant"))?;
            let size = match words.get(2) {
                None => None,
                Some(word) => Some(
                    word.parse::<f32>()
                        .ok()
                        .filter(|size| size.is_finite() && *size > 0.0)
                        .map(shared::world::giants::clamp_size)
                        .ok_or_else(|| format!("Invalid size: {word}"))?,
                ),
            };
            Ok(Command::Giant { kind, size })
        }
        ["giant", ..] => Err(usage("giant")),
        ["gamemode", mode] => GameMode::from_name(mode)
            .map(Command::SetGameMode)
            .ok_or_else(|| usage("gamemode")),
        ["gamemode", ..] => Err(usage("gamemode")),
        ["spectator"] => Ok(Command::ToggleSpectator),
        ["spectator", ..] => Err(usage("spectator")),
        ["gamerule", name] | ["gamerule", name, "true" | "false"]
            if shared::world::WorldRules::NAMES.contains(&name) =>
        {
            Ok(Command::GameRule {
                name: name.to_string(),
                value: words.get(2).map(|value| *value == "true"),
            })
        }
        ["gamerule", name] if shared::world::WorldRules::choices(name).is_some() => {
            Ok(Command::GameRuleChoice {
                name: name.to_string(),
                value: None,
            })
        }
        ["gamerule", name, value]
            if shared::world::WorldRules::choices(name)
                .is_some_and(|words| words.contains(&value)) =>
        {
            Ok(Command::GameRuleChoice {
                name: name.to_string(),
                value: Some(value.to_string()),
            })
        }
        ["gamerule", name] if shared::world::WorldRules::NUMBER_NAMES.contains(&name) => {
            Ok(Command::GameRuleChoice {
                name: name.to_string(),
                value: None,
            })
        }
        ["gamerule", name, value]
            if shared::world::WorldRules::NUMBER_NAMES.contains(&name)
                && value.parse::<u32>().is_ok() =>
        {
            Ok(Command::GameRuleChoice {
                name: name.to_string(),
                value: Some(value.to_string()),
            })
        }
        ["gamerule", ..] => Err(usage("gamerule")),
        ["weather", kind, ref seconds @ ..] if seconds.len() <= 1 => {
            let kind = WeatherKind::from_name(kind).ok_or_else(|| usage("weather"))?;
            let seconds = seconds
                .first()
                .map(|word| {
                    word.parse::<u32>()
                        .ok()
                        .filter(|seconds| *seconds > 0)
                        .ok_or_else(|| format!("Invalid seconds: {word}"))
                })
                .transpose()?;
            Ok(Command::SetWeather { kind, seconds })
        }
        ["weather", ..] => Err(usage("weather")),
        ["disaster", "stop"] => Ok(Command::Disaster(crate::world::disasters::Order::Stop)),
        ["disaster", "list"] => Ok(Command::Disaster(crate::world::disasters::Order::List)),
        ["disaster", kind, ref rest @ ..] if rest.len() <= 3 => {
            let kind = shared::world::disasters::DisasterKind::from_name(kind)
                .ok_or_else(|| usage("disaster"))?;
            let number = |word: Option<&&str>, name: &str| -> Result<Option<u32>, String> {
                word.map(|word| {
                    word.parse::<u32>()
                        .ok()
                        .filter(|&value| value > 0)
                        .ok_or_else(|| format!("Invalid {name}: {word}"))
                })
                .transpose()
            };
            let power = number(rest.first(), "power")?;
            let distance = number(rest.get(1), "distance")?;
            let seconds_in = number(rest.get(2), "seconds")?;
            Ok(Command::Disaster(crate::world::disasters::Order::Start {
                kind,
                power,
                distance,
                seconds_in,
            }))
        }
        ["disaster", ..] => Err(usage("disaster")),
        ["locate", "biome", biome] => Ok(Command::Locate(Place::Biome(biome.to_string()))),
        ["locate", "village"] => Ok(Command::Locate(Place::Village)),
        ["locate", "shipwreck"] => Ok(Command::Locate(Place::Wreck)),
        ["locate", place] if CaveBiome::from_name(place).is_some() => Ok(Command::Locate(
            Place::Cave(CaveBiome::from_name(place).unwrap()),
        )),
        ["locate", place] => DungeonKind::from_name(place)
            .map(|kind| Command::Locate(Place::Dungeon(kind)))
            .ok_or_else(|| usage("locate")),
        ["locate", ..] => Err(usage("locate")),
        ["difficulty", difficulty] => Difficulty::from_name(difficulty)
            .map(Command::SetDifficulty)
            .ok_or_else(|| usage("difficulty")),
        ["difficulty", ..] => Err(usage("difficulty")),
        ["list"] => Ok(Command::List),
        ["list", ..] => Err(usage("list")),
        // a name between quotes may be three words
        ["tp", x, y, z] if !after_words(line, 1).starts_with('"') => {
            let coordinate = |word: &str| {
                Coordinate::parse(word).ok_or_else(|| format!("Invalid coordinate: {word}"))
            };
            Ok(Command::Teleport([
                coordinate(x)?,
                coordinate(y)?,
                coordinate(z)?,
            ]))
        }
        ["tp", ..] => only_player(after_words(line, 1))
            .map(Command::TeleportToPlayer)
            .ok_or_else(|| usage("tp")),
        ["savemap", name, x1, y1, z1, x2, y2, z2] => {
            if !crate::world::saved_map::is_map_name(name) {
                return Err(format!(
                    "Invalid name: {name} (1 to 64 of a-z, 0-9, _ and -)"
                ));
            }
            let coordinate = |word: &str| {
                Coordinate::parse(word).ok_or_else(|| format!("Invalid coordinate: {word}"))
            };
            Ok(Command::SaveMap {
                name: name.to_string(),
                corners: [
                    [coordinate(x1)?, coordinate(y1)?, coordinate(z1)?],
                    [coordinate(x2)?, coordinate(y2)?, coordinate(z2)?],
                ],
            })
        }
        ["savemap", ..] => Err(usage("savemap")),
        ["fill", x1, y1, z1, x2, y2, z2, block, ref rest @ ..] if rest.len() <= 3 => {
            use shared::world::world_edit::{Fill, Mask, Shape};
            let coordinate = |word: &str| {
                Coordinate::parse(word).ok_or_else(|| format!("Invalid coordinate: {word}"))
            };
            let corners = [
                [coordinate(x1)?, coordinate(y1)?, coordinate(z1)?],
                [coordinate(x2)?, coordinate(y2)?, coordinate(z2)?],
            ];
            let material = shared::commands::material_named(block)?;
            let (mut fill, mut shape, mut mask) = (Fill::Solid, Shape::Cuboid, Mask::All);
            for word in rest {
                if let Some(named) = Fill::from_name(word) {
                    fill = named;
                } else if let Some(named) = Shape::from_name(word) {
                    shape = named;
                } else {
                    mask = Mask::from_name(word).ok_or_else(|| usage("fill"))?;
                }
            }
            Ok(Command::Fill {
                corners,
                material,
                fill,
                shape,
                mask,
            })
        }
        ["fill", ..] => Err(usage("fill")),
        ["undo"] => Ok(Command::Undo),
        ["undo", ..] => Err(usage("undo")),
        ["redo"] => Ok(Command::Redo),
        ["redo", ..] => Err(usage("redo")),
        ["agent", "on"] => Ok(Command::Agent(true)),
        ["agent", "off"] => Ok(Command::Agent(false)),
        ["agent", ..] => Err(usage("agent")),
        ["claude", _, ..] => Ok(Command::Claude(after_words(line, 1).trim_end().to_string())),
        // alone, it opens the threads of Claude
        ["claude"] => Ok(Command::Claude(String::new())),
        ["vehicle", ref rest @ ..] => match crate::vehicles::command::parse(rest) {
            Some(command) => command.map(Command::Vehicle),
            None => Err(usage("vehicle")),
        },
        ["orders"] | ["orders", "list"] => Ok(Command::Orders(OrdersAction::List)),
        ["orders", action @ ("take" | "drop"), number] => {
            let number = number
                .parse::<usize>()
                .ok()
                .filter(|&number| number > 0)
                .ok_or_else(|| format!("Invalid number: {number}"))?;
            Ok(Command::Orders(match action {
                "take" => OrdersAction::Take(number),
                _ => OrdersAction::Drop(number),
            }))
        }
        ["orders", ..] => Err(usage("orders")),
        ["transfer", ..] => player_and_reason(after_words(line, 1))
            .and_then(|(name, rest)| {
                let rest = rest?;
                (!rest.contains(char::is_whitespace)).then_some(())?;
                let address = rustcraft_protocol::normalize_address(&rest)?;
                Some(Command::Transfer { name, address })
            })
            .ok_or_else(|| usage("transfer")),
        ["report", ..] => player_and_reason(after_words(line, 1))
            .and_then(|(name, reason)| {
                Some(Command::Report {
                    name,
                    reason: reason?,
                })
            })
            .ok_or_else(|| usage("report")),
        ["party"] | ["party", "list"] => Ok(Command::Party(PartyCommand::List)),
        ["party", "leave"] => Ok(Command::Party(PartyCommand::Leave)),
        ["party", "accept"] => Ok(Command::Party(PartyCommand::Accept { name: None })),
        ["party", action @ ("invite" | "accept" | "kick"), ..] => only_player(after_words(line, 2))
            .map(|name| {
                Command::Party(match action {
                    "invite" => PartyCommand::Invite { name },
                    "accept" => PartyCommand::Accept { name: Some(name) },
                    _ => PartyCommand::Kick { name },
                })
            })
            .ok_or_else(|| usage("party")),
        ["party", ..] => Err(usage("party")),
        ["profile"] => Ok(Command::Profile),
        ["workshop"] => Ok(Command::Workshop(WorkshopAction::View)),
        ["workshop", "buy", cosmetic] => Ok(Command::Workshop(WorkshopAction::Buy {
            cosmetic: cosmetic.to_string(),
        })),
        ["workshop", "equip", cosmetic] => Ok(Command::Workshop(WorkshopAction::Equip {
            cosmetic: cosmetic.to_string(),
        })),
        ["workshop", "unequip", kind] => CosmeticKind::parse(kind)
            .map(|kind| Command::Workshop(WorkshopAction::Unequip { kind }))
            .ok_or_else(|| usage("workshop")),
        ["workshop", ..] => Err(usage("workshop")),
        ["night" | "soiree"] => Ok(Command::Night(PartyCommand::Night)),
        ["night" | "soiree", "stop"] => Ok(Command::Night(PartyCommand::NightStop)),
        ["night" | "soiree", "vote", choice] => choice
            .parse::<u8>()
            .ok()
            .filter(|choice| *choice >= 1)
            .map(|choice| Command::Night(PartyCommand::NightVote { choice }))
            .ok_or_else(|| usage("night")),
        ["night" | "soiree", ..] => Err(usage("night")),
        ["reload"] => Ok(Command::Reload),
        ["reload", ..] => Err(usage("reload")),
        ["packs"] => Ok(Command::Packs),
        ["packs", ..] => Err(usage("packs")),
        ["modules"] => Ok(Command::Modules),
        ["modules", ..] => Err(usage("modules")),
        ["op", ..] => only_player(after_words(line, 1))
            .map(|name| Command::Admin(Admin::Op(name)))
            .ok_or_else(|| usage("op")),
        ["deop", ..] => only_player(after_words(line, 1))
            .map(|name| Command::Admin(Admin::Deop(name)))
            .ok_or_else(|| usage("deop")),
        ["kick", ..] => player_and_reason(after_words(line, 1))
            .map(|(name, reason)| Command::Admin(Admin::Kick { name, reason }))
            .ok_or_else(|| usage("kick")),
        ["ban", ..] => player_and_reason(after_words(line, 1))
            .map(|(name, reason)| Command::Admin(Admin::Ban { name, reason }))
            .ok_or_else(|| usage("ban")),
        ["pardon", ..] => only_player(after_words(line, 1))
            .map(|name| Command::Admin(Admin::Pardon(name)))
            .ok_or_else(|| usage("pardon")),
        ["whitelist", ..] => match words[1..] {
            ["on"] => Some(WhitelistAction::On),
            ["off"] => Some(WhitelistAction::Off),
            ["list"] => Some(WhitelistAction::List),
            ["add", ..] => only_player(after_words(line, 2)).map(WhitelistAction::Add),
            ["remove", ..] => only_player(after_words(line, 2)).map(WhitelistAction::Remove),
            _ => None,
        }
        .map(|action| Command::Admin(Admin::Whitelist(action)))
        .ok_or_else(|| usage("whitelist")),
        _ => match world_commands::parse(&words) {
            Some(command) => command.map(Command::World),
            None => Err(format!("Unknown command: /{line}")),
        },
    }
}

/// Runs `command`, a command of the game (not `List` nor `Admin`, which the handler runs with
/// the lobby and the permissions), for `player`, its author, and returns the answer. `locate`
/// starts the search of a biome by its key from the position of the player, and returns the
/// answer to give at once (`Locator::start`). A world made peaceful loses its hostiles on the
/// next tick (`mob::spawning`). What `/give` finds no room for goes to `overflow`, for the
/// caller to drop at the feet of the player.
pub fn run_command(
    command: Command,
    (time, weather, difficulty): (&mut ServerTime, &mut ServerWeather, &mut Difficulty),
    player: &mut Player,
    locate: impl FnOnce(Place, Vec3) -> String,
    overflow: &mut Vec<ItemStack>,
) -> String {
    match command {
        Command::SetTime { hour, name } => {
            time.0 = next_tick_at(time.0, hour);
            format!("Time set to {name}")
        }
        Command::AddTime(hours) => {
            time.0 += (hours / 24.0 * DAY_DURATION_IN_TICKS as f32) as u64;
            format!("{hours} hours go by")
        }
        Command::Give { item, count, .. } => {
            let lost = player.inventory.add_item_to_inventory(ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: count,
            });
            // What does not fit falls at the feet of the player, a backpack of it at most
            let max_stack = item.get_max_stack();
            let dropped = lost.min(max_stack * MAX_INVENTORY_SLOTS);
            let mut left = dropped;
            while left > 0 {
                let nb = left.min(max_stack);
                overflow.push(ItemStack {
                    item_id: item,
                    item_type: item.get_default_type(),
                    nb,
                });
                left -= nb;
            }
            let given = count - lost + dropped;
            let lost = lost - dropped;
            if lost > 0 {
                format!("Gave {given} {item:?}, {lost} did not fit in the inventory")
            } else if dropped > 0 {
                format!("Gave {given} {item:?}, {dropped} fell at your feet")
            } else {
                format!("Gave {given} {item:?}")
            }
        }
        Command::SetGameMode(mode) => {
            set_game_mode(player, mode);
            format!("Game mode set to {}", mode.name())
        }
        Command::ToggleSpectator => {
            let mode = if player.game_mode.is_spectator() {
                player.mode_before_spectator.unwrap_or(GameMode::Creative)
            } else {
                GameMode::Spectator
            };
            set_game_mode(player, mode);
            format!("Game mode set to {}", mode.name())
        }
        Command::SetWeather { kind, seconds } => {
            weather.set(kind, &mut rand::thread_rng());
            if let Some(seconds) = seconds {
                weather.ticks_left = seconds.saturating_mul(TICKS_PER_SECOND as u32);
            }
            format!("Weather set to {}", kind.name())
        }
        Command::Locate(place) => locate(place, player.position),
        Command::SetDifficulty(new) => {
            *difficulty = new;
            format!("Difficulty set to {}", new.name())
        }
        Command::Teleport([x, y, z]) => {
            let feet = player.position - Vec3::Y * PLAYER_HEIGHT / 2.0;
            let to = Vec3::new(
                x.from(feet.x, true),
                y.from(feet.y, false),
                z.from(feet.z, true),
            );
            let extent = crate::mods::WORLD_EXTENT as f32;
            if to.abs().max_element() > extent {
                return format!("Too far: the world ends {extent} blocks from the origin");
            }
            // still, so that it does not take the fall it was in with it
            player.teleport(
                to + Vec3::Y * PLAYER_HEIGHT / 2.0,
                shared::gravity::Gravity::Down,
            );
            format!("Teleported to {:.1} {:.1} {:.1}", to.x, to.y, to.z)
        }
        // run by the handler
        Command::List
        | Command::Admin(_)
        | Command::Reload
        | Command::Packs
        | Command::Modules
        | Command::Orders(_)
        | Command::GameRule { .. }
        | Command::GameRuleChoice { .. }
        | Command::Transfer { .. }
        | Command::Report { .. }
        | Command::Party(_)
        | Command::Night(_)
        | Command::Profile
        | Command::SaveMap { .. }
        | Command::Giant { .. }
        | Command::KillGiant
        | Command::TeleportToPlayer(_)
        | Command::Workshop(_)
        | Command::Vehicle(_)
        | Command::Fill { .. }
        | Command::World(_)
        | Command::Undo
        | Command::Redo
        | Command::Agent(_)
        | Command::Claude(_)
        | Command::Disaster(_) => String::new(),
    }
}

/// The answer to `/modules`, line by line: the experience of the world, then the official
/// modules it has on and off (`shared::features::OFFICIAL_MODULES`), and the modules of its
/// packs it has on.
pub fn modules_answer(features: &ActiveFeatures) -> Vec<String> {
    let (on, off): (Vec<&str>, Vec<&str>) = OFFICIAL_MODULES
        .into_iter()
        .partition(|id| features.is_enabled(id));
    let others: Vec<&str> = features
        .enabled_modules
        .iter()
        .map(String::as_str)
        .filter(|id| id.contains(':') && !OFFICIAL_MODULES.contains(id))
        .collect();
    let list = |ids: &[&str]| {
        if ids.is_empty() {
            "none".to_string()
        } else {
            ids.join(", ")
        }
    };
    let mut lines = vec![
        format!("Experience: {}", features.experience),
        format!("Modules on: {}", list(&on)),
        format!("Modules off: {}", list(&off)),
    ];
    if !others.is_empty() {
        lines.push(format!("Modules of the packs on: {}", list(&others)));
    }
    lines
}

/// The answer to `/packs`, line by line: each pack of the data folder (`discovered`), with its
/// version, whether the world has it on (those `enabled` names, by id or folder name, every one
/// when `None`), and the state of its mod among the mods loaded (`mods`, by folder name, and
/// whether each was disabled); then the packs the world has on that are not installed, and the
/// mods of no pack of the data folder (the network packs).
pub fn packs_answer(
    discovered: &[DiscoveredPack],
    enabled: Option<&[String]>,
    features: &ActiveFeatures,
    mods: &[(&str, bool)],
) -> Vec<String> {
    let folder = |pack: &DiscoveredPack| {
        pack.path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(pack.manifest.id.as_str())
            .to_string()
    };
    let is_on = |pack: &DiscoveredPack| {
        pack.manifest.category == PackCategory::Core
            || enabled.is_none_or(|enabled| {
                enabled
                    .iter()
                    .any(|id| *id == pack.manifest.id || *id == folder(pack))
            })
    };
    let mod_state = |name: &str| match mods.iter().find(|(pack, _)| *pack == name) {
        Some((_, true)) => ", mod disabled (/reload starts it again)",
        Some((_, false)) => ", mod running",
        None => "",
    };
    let mut lines = vec![format!("{} packs:", discovered.len())];
    for pack in discovered {
        let on = is_on(pack);
        let state = if pack.manifest.category == PackCategory::Core {
            "base game"
        } else if on {
            "on"
        } else {
            "off"
        };
        let name = folder(pack);
        let mod_state = match mod_state(&name) {
            "" if on && pack.has_wasm => ", mod not loaded",
            state => state,
        };
        lines.push(format!(
            "{} {}: {state}{mod_state}",
            pack.manifest.id, pack.manifest.version
        ));
    }
    let known = |id: &str| {
        discovered
            .iter()
            .any(|pack| pack.manifest.id == id || folder(pack) == id)
    };
    for id in features.enabled_packs.iter().filter(|id| !known(id)) {
        let version = features
            .pack_versions
            .get(id)
            .map_or(String::new(), |version| format!(" {version}"));
        lines.push(format!(
            "{id}{version}: on, not installed (its blocks, items and mobs are kept)"
        ));
    }
    for (name, disabled) in mods.iter().filter(|(name, _)| !known(name)) {
        let state = if *disabled { "disabled" } else { "running" };
        lines.push(format!("{name}: network pack, mod {state}"));
    }
    lines
}

/// The first tick from `now` on at `hour`, from midnight. The clock only moves forward: the
/// autosave and the spawning of the mobs count on it.
pub fn next_tick_at(now: u64, hour: f32) -> u64 {
    let from_midnight = (hour / 24.0 * DAY_DURATION_IN_TICKS as f32) as u64;
    let in_day = (MIDNIGHT_IN_DAY + from_midnight) % DAY_DURATION_IN_TICKS;
    let start_of_day = now - now % DAY_DURATION_IN_TICKS;
    let tick = start_of_day + in_day;
    if tick < now {
        tick + DAY_DURATION_IN_TICKS
    } else {
        tick
    }
}

/// The hour of the day at `tick`, from midnight, as `next_tick_at` reads it.
pub fn hour_at(tick: u64) -> f32 {
    let from_midnight = tick % DAY_DURATION_IN_TICKS + DAY_DURATION_IN_TICKS - MIDNIGHT_IN_DAY;
    (from_midnight % DAY_DURATION_IN_TICKS) as f32 / DAY_DURATION_IN_TICKS as f32 * 24.0
}

#[cfg(test)]
mod reference;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_messages_starting_with_a_slash_are_commands() {
        assert_eq!(command_line("/time set day"), Some("time set day"));
        assert_eq!(command_line("hello /time set day"), None);
        assert_eq!(command_line(" /time set day"), None);
    }

    #[test]
    fn savemap_takes_a_plain_name_and_two_corners() {
        assert_eq!(
            parse_command("savemap arena-1 ~ ~-1 ~ 10 70 -4.5"),
            Ok(Command::SaveMap {
                name: "arena-1".to_string(),
                corners: [
                    [
                        Coordinate::Relative(0.0),
                        Coordinate::Relative(-1.0),
                        Coordinate::Relative(0.0)
                    ],
                    [
                        Coordinate::Absolute(10.0),
                        Coordinate::Absolute(70.0),
                        Coordinate::Absolute(-4.5)
                    ],
                ],
            })
        );
        assert_eq!(
            parse_command("savemap ../arena 0 0 0 1 1 1"),
            Err("Invalid name: ../arena (1 to 64 of a-z, 0-9, _ and -)".to_string())
        );
        assert_eq!(
            parse_command("savemap arena 0 0 0 1 1 up"),
            Err("Invalid coordinate: up".to_string())
        );
        for wrong in ["savemap", "savemap arena", "savemap arena 0 0 0 1 1"] {
            assert_eq!(parse_command(wrong), Err(usage("savemap")), "{wrong}");
        }
    }

    #[test]
    fn fill_takes_two_corners_a_block_and_may_name_its_fill_and_shape() {
        use shared::world::world_edit::{Fill, Mask, Shape};
        let Ok(Command::Fill {
            corners,
            material,
            fill,
            shape,
            mask,
        }) = parse_command("fill ~ ~-1 ~ 10 64 -3 stone")
        else {
            panic!("a fill");
        };
        assert_eq!(corners[0][1], Coordinate::Relative(-1.0));
        assert_eq!(corners[1][2], Coordinate::Absolute(-3.0));
        assert_eq!(
            material.0.first().map(|block| block.id),
            shared::world::BlockId::from_name("stone")
        );
        assert_eq!((fill, shape), (Fill::Solid, Shape::Cuboid));
        assert_eq!(mask, Mask::All);
        let Ok(Command::Fill {
            material,
            fill,
            shape,
            ..
        }) = parse_command("fill 0 0 0 4 4 4 air sphere hollow")
        else {
            panic!("a fill");
        };
        assert!(material.is_air());
        assert_eq!((fill, shape), (Fill::Hollow, Shape::Sphere));
        let Ok(Command::Fill { material, mask, .. }) =
            parse_command("fill 0 0 0 4 4 4 stone,stone,stone,glass empty")
        else {
            panic!("a fill of the empty cells with a mix");
        };
        assert_eq!(mask, Mask::Empty);
        let glass = shared::world::BlockId::from_name("glass");
        let of_glass = material.0.iter().filter(|block| Some(block.id) == glass);
        assert!(of_glass.count() * 2 < material.0.len());
        assert_eq!(parse_command("undo"), Ok(Command::Undo));
        assert_eq!(parse_command("redo"), Ok(Command::Redo));
        for wrong in ["fill", "fill 0 0 0 1 1 1", "fill 0 0 0 1 1 1 stone round"] {
            assert_eq!(parse_command(wrong), Err(usage("fill")), "{wrong}");
        }
        assert!(parse_command("fill 0 0 0 1 1 1 no_such_block").is_err());
        assert!(parse_command("fill 0 0 x 1 1 1 stone").is_err());
    }

    #[test]
    fn claude_takes_the_rest_of_the_line_as_typed_and_alone_opens_the_threads() {
        assert_eq!(
            parse_command("claude  build me a house, here: 2 floors!"),
            Ok(Command::Claude("build me a house, here: 2 floors!".into()))
        );
        assert_eq!(parse_command("claude"), Ok(Command::Claude(String::new())));
        assert_eq!(
            parse_command("claude   "),
            Ok(Command::Claude(String::new()))
        );
    }

    #[test]
    fn agent_takes_on_or_off_only() {
        assert_eq!(parse_command("agent on"), Ok(Command::Agent(true)));
        assert_eq!(parse_command("agent off"), Ok(Command::Agent(false)));
        for wrong in ["agent", "agent yes", "agent on now"] {
            assert_eq!(parse_command(wrong), Err(usage("agent")), "{wrong}");
        }
    }

    #[test]
    fn time_is_set_to_a_moment_or_an_hour_and_moves_on_by_hours() {
        for (name, hour) in shared::commands::MOMENTS {
            let Ok(Command::SetTime { hour: read, .. }) =
                parse_command(&format!("time  set   {name} "))
            else {
                panic!("{name}");
            };
            assert_eq!(read, hour, "{name}");
        }
        let Ok(Command::SetTime { hour, .. }) = parse_command("time set 7.5") else {
            panic!("an hour of the day");
        };
        assert_eq!(hour, 7.5);
        assert_eq!(parse_command("time add 6"), Ok(Command::AddTime(6.0)));
        for wrong in [
            "time",
            "time set",
            "time set teatime",
            "time set 25",
            "time set -1",
            "time set NaN",
            "time add day",
            "time add -3",
            "time set day 1",
        ] {
            assert_eq!(parse_command(wrong), Err(usage("time")), "{wrong}");
        }
    }

    #[test]
    fn give_takes_an_item_a_count_and_may_name_who_gets_it() {
        let give = |item, count, to: Option<&str>| {
            Ok(Command::Give {
                item,
                count,
                to: to.map(str::to_string),
            })
        };
        assert_eq!(parse_command("give dirt 3"), give(ItemId::Dirt, 3, None));
        assert_eq!(
            parse_command("give oak_log 64"),
            give(ItemId::OakLog, 64, None)
        );
        assert_eq!(
            parse_command("give OAK_LOG 1"),
            give(ItemId::OakLog, 1, None)
        );
        assert_eq!(
            parse_command("give OakLog 1"),
            give(ItemId::OakLog, 1, None)
        );
        assert_eq!(
            parse_command("give crafting_table 2"),
            give(ItemId::CraftingTable, 2, None)
        );
        assert_eq!(
            parse_command("give dirt 3 Ada"),
            give(ItemId::Dirt, 3, Some("Ada"))
        );
        for wrong in ["give", "give dirt"] {
            assert_eq!(parse_command(wrong), Err(usage("give")), "{wrong}");
        }
    }

    #[test]
    fn giant_names_a_family_and_brings_its_size_within_the_range_of_the_giants() {
        use shared::world::giants::{FAMILIES, SIZE_RANGE};
        let (least, most) = (*SIZE_RANGE.start(), *SIZE_RANGE.end());
        let inside = (least + most) / 2.0;
        for (name, kind) in FAMILIES {
            let giant = |size| Ok(Command::Giant { kind, size });
            assert_eq!(parse_command(&format!("giant {name}")), giant(None));
            let sized = |size: f32| parse_command(&format!("giant {name} {size}"));
            assert_eq!(sized(inside), giant(Some(inside)));
            assert_eq!(sized(most * 10.0), giant(Some(most)));
            assert_eq!(sized(least / 2.0), giant(Some(least)));
        }
        assert_eq!(parse_command("giant kill"), Ok(Command::KillGiant));
        for wrong in ["giant", "giant sheep", "giant titan 16 2", "giant kill 16"] {
            assert_eq!(parse_command(wrong), Err(usage("giant")), "{wrong}");
        }
        for size in ["0", "-4", "big", "NaN", "inf"] {
            assert_eq!(
                parse_command(&format!("giant titan {size}")),
                Err(format!("Invalid size: {size}")),
                "{size}"
            );
        }
    }

    #[test]
    fn give_refuses_unknown_items_and_counts_that_are_not_positive() {
        assert_eq!(
            parse_command("give emerald 1"),
            Err("Unknown item: emerald".to_string())
        );
        // Only the names of the items, not anything serde would accept
        let answer = parse_command("give oak__log 1").unwrap_err();
        assert!(answer.starts_with("Unknown item: oak__log"), "{answer}");
        for count in ["0", "-1", "two", "99999999999"] {
            assert_eq!(
                parse_command(&format!("give dirt {count}")),
                Err(format!("Invalid count: {count}")),
                "{count}"
            );
        }
    }

    #[test]
    fn a_line_the_server_reads_is_not_told_wrong_while_it_is_typed() {
        use shared::commands::{complete, ModNames};
        for line in [
            "fill ~ ~ ~ ~4 ~4 ~4 stone",
            "fill 0 0 0 4 4 4 stone,glass empty",
            "fill 0 0 0 4 4 4 stone hollow empty",
            "fill 0 0 0 4 4 4 stone sphere",
            "time set dawn",
            "time set 7.5",
            "time add 2",
            "weather rain 60",
            "give dirt 3 Ada",
            "summon sheep",
            "summon sheep 3",
            "summon sheep baby",
            "summon sheep 3 ~ ~ ~5 baby still",
            "kill hostiles",
            "kill sheep 20",
            "kill wolf tame",
            "kill wolf 8 tame",
            "kill 2110000000000000000000000000000000000 tame",
            "effect clear",
            "effect swiftness 60 2 Ada",
            "heal",
            "heal Ada",
            "clear all",
            "clear dirt Ada",
            "enchant sharpness",
            "enchant sharpness 2",
            "spawnpoint",
            "spawnpoint 0 64 0",
            "explode ~ ~ ~10 4",
            "lightning ~5 ~",
            "sound mob/sheep/cry1",
            "sound mob/sheep/cry1 0.5",
            "title The mine | opens tonight",
            "seed",
            "find glass 32",
            "setblock ~ ~ ~ glass",
            "replace 0 0 0 4 4 4 stone glass",
            "copy 0 0 0 4 4 4",
            "cut 0 0 0 4 4 4",
            "paste ~ ~ ~",
            "paste ~ ~ ~ 90",
            "paste ~ ~ ~ skip_air",
            "paste ~ ~ ~ 270 skip_air",
            "stack 0 0 0 4 4 4 east 3",
            "blueprint list",
            "blueprint load hut",
            "blueprint save hut 0 0 0 4 4 4",
        ] {
            let read = parse_command(line);
            assert!(read.is_ok(), "/{line}: {read:?}");
            let typed = complete(&format!("/{line}"), &ModNames::default()).unwrap();
            assert_eq!(typed.error, None, "/{line}");
        }
    }

    #[test]
    fn every_command_the_chat_knows_is_read_and_answers_its_usage() {
        // however many commands there are: each one the chat completes is one of the server, and
        // typed without its arguments it runs, or answers the usage the chat shows
        for command in shared::commands::COMMANDS {
            let shown = format!("Usage: {}", command.usage());
            match parse_command(command.name) {
                Ok(_) => assert!(
                    command
                        .args
                        .iter()
                        .all(|arg| matches!(arg, shared::commands::Arg::Optional(_)))
                        || ["orders", "party", "workshop", "night", "soiree", "claude"]
                            .contains(&command.name),
                    "/{} runs without its arguments",
                    command.name
                ),
                Err(answer) => {
                    // `/soiree` is `/night` under another name
                    let shown = shown.replace("/soiree", "/night");
                    assert_eq!(answer, shown, "/{}", command.name);
                }
            }
        }
        for name in OPEN_COMMANDS.iter().filter(|name| **name != "sign") {
            assert!(
                shared::commands::COMMANDS.iter().any(|c| c.name == *name),
                "{name}"
            );
        }
    }

    #[test]
    fn gamerule_sets_or_tells_a_rule_of_the_world() {
        assert_eq!(
            parse_command("gamerule hunger false"),
            Ok(Command::GameRule {
                name: "hunger".into(),
                value: Some(false)
            })
        );
        assert_eq!(
            parse_command("gamerule pvp"),
            Ok(Command::GameRule {
                name: "pvp".into(),
                value: None
            })
        );
        // Every rule of the moves, the older names kept, and the usage names them all
        for name in shared::world::WorldRules::MOVE_NAMES {
            assert_eq!(
                parse_command(&format!("gamerule {name} false")),
                Ok(Command::GameRule {
                    name: name.into(),
                    value: Some(false)
                })
            );
            assert!(usage("gamerule").contains(name), "{name}");
        }
        for name in shared::world::WorldRules::NAMES {
            assert!(usage("gamerule").contains(name), "{name}");
            assert_eq!(
                parse_command(&format!("gamerule {name}")),
                Ok(Command::GameRule {
                    name: name.into(),
                    value: None
                })
            );
        }
        for old in ["gliding", "grappling", "ziplining"] {
            assert!(shared::world::WorldRules::MOVE_NAMES.contains(&old));
        }
        // The rule of the fights takes a style
        assert_eq!(
            parse_command("gamerule combat classic"),
            Ok(Command::GameRuleChoice {
                name: "combat".into(),
                value: Some("classic".into())
            })
        );
        assert_eq!(
            parse_command("gamerule combat"),
            Ok(Command::GameRuleChoice {
                name: "combat".into(),
                value: None
            })
        );
        assert!(usage("gamerule").contains("combat"));
        for wrong in [
            "gamerule",
            "gamerule keepInventory true",
            "gamerule pvp yes",
            "gamerule pvp classic",
            "gamerule combat true",
            "gamerule combat crossed now",
        ] {
            assert_eq!(parse_command(wrong), Err(usage("gamerule")), "{wrong}");
        }
    }

    #[test]
    fn gamerule_drilling_false_forbids_the_drills() {
        let Ok(Command::GameRule {
            name,
            value: Some(value),
        }) = parse_command("gamerule drilling false")
        else {
            panic!("not a rule set");
        };
        // as the server runs it
        let mut rules = shared::world::WorldRules::default();
        assert!(rules.drilling);
        assert!(rules.set(&name, value));
        assert!(!rules.drilling);
    }

    #[test]
    fn tp_takes_three_coordinates() {
        assert_eq!(
            parse_command("tp 10 ~ ~-2"),
            Ok(Command::Teleport([
                Coordinate::Absolute(10.0),
                Coordinate::Relative(0.0),
                Coordinate::Relative(-2.0),
            ]))
        );
        assert_eq!(
            parse_command("tp 1 up 3"),
            Err("Invalid coordinate: up".to_string())
        );
        for wrong in ["tp", "tp 1 2", "tp 1 2 3 4"] {
            assert_eq!(parse_command(wrong), Err(usage("tp")), "{wrong}");
        }
    }

    #[test]
    fn tp_takes_a_player_by_name_even_one_of_three_words() {
        assert_eq!(
            parse_command("tp Alice"),
            Ok(Command::TeleportToPlayer("Alice".into()))
        );
        assert_eq!(
            parse_command(r#"tp "Bad Guy Two""#),
            Ok(Command::TeleportToPlayer("Bad Guy Two".into()))
        );
        assert_eq!(parse_command("tp Alice Bob"), Err(usage("tp")));
    }

    #[test]
    fn tp_takes_its_author_there_still_its_feet_at_y() {
        let run = |command, player: &mut Player| {
            run_command(
                command,
                (
                    &mut ServerTime(0),
                    &mut ServerWeather::new(&mut rand::thread_rng()),
                    &mut Difficulty::Normal,
                ),
                player,
                |_, _| unreachable!(),
                &mut Vec::new(),
            )
        };
        let mut player = Player {
            position: Vec3::new(3.0, 70.0 + PLAYER_HEIGHT / 2.0, 4.0),
            velocity: Vec3::new(0.0, -30.0, 0.0),
            fall_distance: 40.0,
            ..Default::default()
        };
        let answer = run(parse_command("tp 100 -200 ~-1").unwrap(), &mut player);
        assert_eq!(answer, "Teleported to 100.5 -200.0 3.0");
        assert_eq!(
            player.position,
            Vec3::new(100.5, -200.0 + PLAYER_HEIGHT / 2.0, 3.0)
        );
        assert_eq!(player.velocity, Vec3::ZERO);
        assert_eq!(player.fall_distance, 0.0);

        let answer = run(parse_command("tp 40000000 64 0").unwrap(), &mut player);
        assert!(answer.starts_with("Too far"), "{answer}");
        assert_eq!(player.position.x, 100.5);
    }

    #[test]
    fn gamemode_takes_creative_survival_or_adventure() {
        assert_eq!(
            parse_command("gamemode creative"),
            Ok(Command::SetGameMode(GameMode::Creative))
        );
        assert_eq!(
            parse_command("gamemode Survival"),
            Ok(Command::SetGameMode(GameMode::Survival))
        );
        assert_eq!(
            parse_command("gamemode adventure"),
            Ok(Command::SetGameMode(GameMode::Adventure))
        );
        for wrong in ["gamemode", "gamemode watcher", "gamemode creative now"] {
            assert_eq!(parse_command(wrong), Err(usage("gamemode")), "{wrong}");
        }
    }

    #[test]
    fn gamemode_changes_the_mode_of_its_author() {
        let mut player = Player::default();
        let answer = run_command(
            Command::SetGameMode(GameMode::Creative),
            (
                &mut ServerTime(0),
                &mut ServerWeather::new(&mut rand::thread_rng()),
                &mut Difficulty::Normal,
            ),
            &mut player,
            |_, _| unreachable!(),
            &mut Vec::new(),
        );
        assert_eq!(player.game_mode, GameMode::Creative);
        assert_eq!(answer, "Game mode set to creative");
    }

    #[test]
    fn spectator_switches_its_author_in_and_back_to_the_mode_it_had() {
        assert_eq!(parse_command("spectator"), Ok(Command::ToggleSpectator));
        assert_eq!(parse_command("spectator now"), Err(usage("spectator")));
        assert_eq!(
            parse_command("gamemode spectator"),
            Ok(Command::SetGameMode(GameMode::Spectator))
        );
        let run = |player: &mut Player| {
            run_command(
                Command::ToggleSpectator,
                (
                    &mut ServerTime(0),
                    &mut ServerWeather::new(&mut rand::thread_rng()),
                    &mut Difficulty::Normal,
                ),
                player,
                |_, _| unreachable!(),
                &mut Vec::new(),
            )
        };
        for mode in GameMode::WORLD_DEFAULTS {
            let mut player = Player {
                game_mode: mode,
                ..Player::default()
            };
            run(&mut player);
            assert_eq!(player.game_mode, GameMode::Spectator);
            run(&mut player);
            assert_eq!(player.game_mode, mode, "back from spectator");
        }
        // a spectator that came back from a save goes to the mode that builds
        let mut loaded = Player {
            game_mode: GameMode::Spectator,
            ..Player::default()
        };
        run(&mut loaded);
        assert!(loaded.game_mode.may_build() && loaded.game_mode.can_fly());
    }

    #[test]
    fn difficulty_takes_a_name_and_sets_that_of_the_world() {
        assert_eq!(
            parse_command("difficulty peaceful"),
            Ok(Command::SetDifficulty(Difficulty::Peaceful))
        );
        for wrong in ["difficulty", "difficulty extreme", "difficulty normal now"] {
            assert_eq!(parse_command(wrong), Err(usage("difficulty")), "{wrong}");
        }
        let mut difficulty = Difficulty::Normal;
        let answer = run_command(
            Command::SetDifficulty(Difficulty::Peaceful),
            (
                &mut ServerTime(0),
                &mut ServerWeather::new(&mut rand::thread_rng()),
                &mut difficulty,
            ),
            &mut Player::default(),
            |_, _| unreachable!(),
            &mut Vec::new(),
        );
        assert_eq!(difficulty, Difficulty::Peaceful);
        assert_eq!(answer, "Difficulty set to peaceful");
    }

    #[test]
    fn weather_takes_clear_rain_or_thunder_and_may_take_its_seconds() {
        let weather = |kind, seconds| Ok(Command::SetWeather { kind, seconds });
        assert_eq!(
            parse_command("weather rain"),
            weather(WeatherKind::Rain, None)
        );
        assert_eq!(
            parse_command(" weather  thunder"),
            weather(WeatherKind::Thunder, None)
        );
        assert_eq!(
            parse_command("weather rain 600"),
            weather(WeatherKind::Rain, Some(600))
        );
        for wrong in ["weather", "weather snow", "weather rain 600 now"] {
            assert_eq!(parse_command(wrong), Err(usage("weather")), "{wrong}");
        }
        assert!(parse_command("weather rain soon").is_err());
    }

    #[test]
    fn weather_sets_the_weather_for_a_natural_spell_and_says_so() {
        let mut weather = ServerWeather::new(&mut rand::thread_rng());
        let answer = run_command(
            Command::SetWeather {
                kind: WeatherKind::Rain,
                seconds: None,
            },
            (&mut ServerTime(0), &mut weather, &mut Difficulty::Normal),
            &mut Player::default(),
            |_, _| unreachable!(),
            &mut Vec::new(),
        );
        assert_eq!(answer, "Weather set to rain");
        assert_eq!(weather.kind, WeatherKind::Rain);
        assert!(shared::world::STORM_TICKS.contains(&weather.ticks_left));
    }

    #[test]
    fn every_place_the_server_locates_is_in_the_usage_and_every_place_of_the_usage_is_read() {
        let locate = shared::commands::COMMANDS
            .iter()
            .find(|command| command.name == "locate")
            .unwrap();
        let shared::commands::Arg::Place(places) = locate.args[0] else {
            panic!("{locate:?}")
        };
        let kinds = DungeonKind::ALL.map(DungeonKind::name);
        for name in kinds.iter().chain(&CaveBiome::ALL.map(CaveBiome::name)) {
            assert!(places.contains(name), "{name} is missing from {places:?}");
        }
        for place in places.iter().filter(|place| **place != "biome") {
            assert!(
                matches!(
                    parse_command(&format!("locate {place}")),
                    Ok(Command::Locate(_))
                ),
                "{place}"
            );
        }
    }

    #[test]
    fn locate_searches_a_biome_from_its_author() {
        assert_eq!(
            parse_command("locate biome jungle"),
            Ok(Command::Locate(Place::Biome("jungle".into())))
        );
        assert_eq!(
            parse_command("locate village"),
            Ok(Command::Locate(Place::Village))
        );
        for wrong in [
            "locate",
            "locate jungle",
            "locate biome",
            "locate biome a b",
            "locate village a",
        ] {
            assert_eq!(parse_command(wrong), Err(usage("locate")), "{wrong}");
        }
        let player = Player {
            position: Vec3::new(10.0, 70.0, -3.0),
            ..Player::default()
        };
        let answer = run_command(
            Command::Locate(Place::Biome("mymod:mangrove".into())),
            (
                &mut ServerTime(0),
                &mut ServerWeather::new(&mut rand::thread_rng()),
                &mut Difficulty::Normal,
            ),
            &mut player.clone(),
            |place, from| format!("{place:?} from {from}"),
            &mut Vec::new(),
        );
        assert_eq!(
            answer,
            format!("Biome(\"mymod:mangrove\") from {}", player.position)
        );
    }

    #[test]
    fn unknown_commands_are_named_in_the_answer() {
        assert_eq!(
            parse_command("fly"),
            Err("Unknown command: /fly".to_string())
        );
        assert_eq!(parse_command(""), Err("Unknown command: /".to_string()));
    }

    #[test]
    fn the_clock_moves_forward_to_the_next_time_it_shows_the_hour() {
        let day = DAY_DURATION_IN_TICKS;
        for now in [0, 1, day / 2, 3 * day + MIDNIGHT_IN_DAY + 1, 5 * day - 1] {
            for hour in [0.0, 6.0, 7.5, 12.0, 18.0, 23.0] {
                let then = next_tick_at(now, hour);
                assert!((now..now + day).contains(&then), "{now} to {hour}: {then}");
                assert!((hour_at(then) - hour).abs() < 0.1, "{now} to {hour}");
                // already there, the clock stays
                assert_eq!(next_tick_at(then, hour), then);
            }
        }
        assert_eq!(
            next_tick_at(0, 12.0),
            shared::NOON_IN_DAY,
            "noon is the noon of the sky"
        );
    }

    #[test]
    fn every_command_but_list_orders_report_party_night_profile_and_workshop_is_an_operators() {
        for command in shared::commands::COMMANDS {
            let refused = refusal(command.name, true, false);
            assert_eq!(
                refused.is_some(),
                !matches!(
                    command.name,
                    "list"
                        | "orders"
                        | "report"
                        | "party"
                        | "night"
                        | "soiree"
                        | "profile"
                        | "workshop"
                ),
                "{}",
                command.name
            );
            assert_eq!(refusal(command.name, true, true), None);
        }
        assert_eq!(
            refusal("give", true, false).as_deref(),
            Some("You must be an operator to use /give")
        );
        // the commands of the mods too, but an unknown one is answered as unknown
        assert!(refusal("tower", true, false).is_some());
        assert_eq!(refusal("fly", false, false), None);
        assert_eq!(refusal("sign", true, false), None);
    }

    #[test]
    fn workshop_opens_buys_wears_and_takes_off() {
        assert_eq!(
            parse_command("workshop"),
            Ok(Command::Workshop(WorkshopAction::View))
        );
        assert_eq!(
            parse_command("workshop buy trail_frost"),
            Ok(Command::Workshop(WorkshopAction::Buy {
                cosmetic: "trail_frost".into()
            }))
        );
        assert_eq!(
            parse_command("workshop equip title_spark"),
            Ok(Command::Workshop(WorkshopAction::Equip {
                cosmetic: "title_spark".into()
            }))
        );
        assert_eq!(
            parse_command("workshop unequip aura"),
            Ok(Command::Workshop(WorkshopAction::Unequip {
                kind: CosmeticKind::Aura
            }))
        );
        for wrong in [
            "workshop unequip hat",
            "workshop sell trail_frost",
            "workshop buy",
        ] {
            assert_eq!(parse_command(wrong), Err(usage("workshop")), "{wrong}");
        }
    }

    #[test]
    fn op_deop_pardon_take_a_player() {
        let admin = |admin| Ok(Command::Admin(admin));
        assert_eq!(parse_command("op Steve"), admin(Admin::Op("Steve".into())));
        assert_eq!(
            parse_command("deop steve"),
            admin(Admin::Deop("steve".into()))
        );
        assert_eq!(
            parse_command("pardon steve"),
            admin(Admin::Pardon("steve".into()))
        );
        assert_eq!(parse_command("op"), Err(usage("op")));
        assert_eq!(parse_command("deop a b"), Err(usage("deop")));
        assert_eq!(parse_command("pardon"), Err(usage("pardon")));
    }

    #[test]
    fn report_takes_a_player_and_a_reason_that_cannot_be_left_out() {
        assert_eq!(
            parse_command(r#"report "Bad Guy" spams the chat"#),
            Ok(Command::Report {
                name: "Bad Guy".into(),
                reason: "spams the chat".into()
            })
        );
        assert_eq!(parse_command("report steve"), Err(usage("report")));
        assert_eq!(parse_command("report"), Err(usage("report")));
        assert_eq!(refusal("report", true, false), None);
    }

    #[test]
    fn party_takes_an_action_and_a_player_when_it_needs_one() {
        let party = |line| parse_command(line);
        assert_eq!(party("party"), Ok(Command::Party(PartyCommand::List)));
        assert_eq!(party("party list"), Ok(Command::Party(PartyCommand::List)));
        assert_eq!(
            party("party leave"),
            Ok(Command::Party(PartyCommand::Leave))
        );
        assert_eq!(
            party("party invite Blair"),
            Ok(Command::Party(PartyCommand::Invite {
                name: "Blair".to_string()
            }))
        );
        assert_eq!(
            party("party accept"),
            Ok(Command::Party(PartyCommand::Accept { name: None }))
        );
        assert_eq!(
            party("party accept Alex"),
            Ok(Command::Party(PartyCommand::Accept {
                name: Some("Alex".to_string())
            }))
        );
        assert_eq!(
            party("party kick Casey"),
            Ok(Command::Party(PartyCommand::Kick {
                name: "Casey".to_string()
            }))
        );
        for wrong in [
            "party invite",
            "party kick",
            "party join Alex",
            "party leave now",
        ] {
            assert_eq!(party(wrong), Err(usage("party")), "{wrong}");
        }
        assert_eq!(refusal("party", true, false), None);
    }

    #[test]
    fn night_starts_votes_and_stops_in_english_and_in_french() {
        for name in ["night", "soiree"] {
            let night = |rest: &str| parse_command(&format!("{name}{rest}"));
            assert_eq!(night(""), Ok(Command::Night(PartyCommand::Night)));
            assert_eq!(night(" stop"), Ok(Command::Night(PartyCommand::NightStop)));
            assert_eq!(
                night(" vote 2"),
                Ok(Command::Night(PartyCommand::NightVote { choice: 2 }))
            );
            for wrong in [" vote", " vote 0", " vote x", " go"] {
                assert_eq!(night(wrong), Err(usage("night")), "{wrong}");
            }
            assert_eq!(refusal(name, true, false), None);
        }
    }

    #[test]
    fn transfer_takes_a_player_and_an_address() {
        assert_eq!(
            parse_command("transfer steve Play.Example:25001"),
            Ok(Command::Transfer {
                name: "steve".into(),
                address: "play.example:25001".into()
            })
        );
        assert_eq!(
            parse_command(r#"transfer "Bad Guy" 127.0.0.1"#),
            Ok(Command::Transfer {
                name: "Bad Guy".into(),
                address: format!("127.0.0.1:{}", rustcraft_protocol::DEFAULT_PORT)
            })
        );
        for line in [
            "transfer",
            "transfer steve",
            "transfer steve a b",
            "transfer steve bad/host",
        ] {
            assert_eq!(parse_command(line), Err(usage("transfer")), "{line}");
        }
    }

    #[test]
    fn kick_and_ban_take_a_player_and_the_rest_of_the_line_as_reason() {
        assert_eq!(
            parse_command("kick steve"),
            Ok(Command::Admin(Admin::Kick {
                name: "steve".into(),
                reason: None
            }))
        );
        assert_eq!(
            parse_command(" ban  steve   griefed  my house "),
            Ok(Command::Admin(Admin::Ban {
                name: "steve".into(),
                reason: Some("griefed  my house".into())
            }))
        );
        assert_eq!(parse_command("kick"), Err(usage("kick")));
        assert_eq!(parse_command("ban"), Err(usage("ban")));
    }

    #[test]
    fn a_name_with_spaces_is_typed_between_quotes() {
        let name = |line: &str| match parse_command(line) {
            Ok(Command::Admin(Admin::Op(name))) => Some((name, None)),
            Ok(Command::Admin(Admin::Ban { name, reason })) => Some((name, reason)),
            Ok(Command::Admin(Admin::Whitelist(WhitelistAction::Add(name)))) => Some((name, None)),
            Ok(other) => panic!("{other:?}"),
            Err(_) => None,
        };
        let bad_guy = || "Bad  Guy".to_string();
        assert_eq!(name(r#"op "Bad  Guy""#), Some((bad_guy(), None)));
        assert_eq!(name(r#"whitelist add "Bad  Guy""#), Some((bad_guy(), None)));
        assert_eq!(
            name(r#"ban "Bad  Guy" for "that""#),
            Some((bad_guy(), Some(r#"for "that""#.into())))
        );
        assert_eq!(name(r#"op "a\"b""#), Some((r#"a"b"#.into(), None)));
        for wrong in [r#"op """#, r#"op "a b"#, r#"op "a"b"#, r#"op "a" b"#] {
            assert_eq!(name(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn whitelist_takes_an_action() {
        let whitelist = |action| Ok(Command::Admin(Admin::Whitelist(action)));
        assert_eq!(
            parse_command("whitelist on"),
            whitelist(WhitelistAction::On)
        );
        assert_eq!(
            parse_command("whitelist off"),
            whitelist(WhitelistAction::Off)
        );
        assert_eq!(
            parse_command("whitelist list"),
            whitelist(WhitelistAction::List)
        );
        assert_eq!(
            parse_command("whitelist add alex"),
            whitelist(WhitelistAction::Add("alex".into()))
        );
        assert_eq!(
            parse_command("whitelist remove alex"),
            whitelist(WhitelistAction::Remove("alex".into()))
        );
        for wrong in [
            "whitelist",
            "whitelist add",
            "whitelist on now",
            "whitelist clear",
        ] {
            assert_eq!(parse_command(wrong), Err(usage("whitelist")), "{wrong}");
        }
    }

    #[test]
    fn packs_and_modules_take_no_argument() {
        assert_eq!(parse_command("packs"), Ok(Command::Packs));
        assert_eq!(parse_command("packs all"), Err(usage("packs")));
        assert_eq!(parse_command("modules"), Ok(Command::Modules));
        assert_eq!(parse_command("modules all"), Err(usage("modules")));
        assert!(refusal("packs", true, false).is_some());
        assert!(refusal("modules", true, false).is_some());
    }

    #[test]
    fn modules_names_the_experience_and_the_modules_on_and_off() {
        let all = ActiveFeatures::all_default();
        let lines = modules_answer(&all);
        assert_eq!(lines[0], "Experience: full");
        assert_eq!(
            lines[1],
            format!("Modules on: {}", OFFICIAL_MODULES.join(", "))
        );
        assert_eq!(lines[2], "Modules off: none");
        assert_eq!(lines.len(), 3);

        let mut some = all.clone();
        some.experience = "classic".to_string();
        some.enabled_modules.remove(shared::features::ids::MAGIC);
        some.enabled_modules.remove(shared::features::ids::PORTALS);
        some.enabled_modules.insert("abyss:depths".to_string());
        let lines = modules_answer(&some);
        assert_eq!(lines[0], "Experience: classic");
        assert!(!lines[1].contains("rustcraft:magic"), "{}", lines[1]);
        assert!(lines[1].contains("rustcraft:core"), "{}", lines[1]);
        assert_eq!(lines[2], "Modules off: rustcraft:magic, rustcraft:portals");
        assert_eq!(lines[3], "Modules of the packs on: abyss:depths");
    }

    #[test]
    fn packs_names_each_pack_its_version_whether_it_is_on_and_its_mod() {
        let pack = |id: &str, category: PackCategory, has_wasm: bool| DiscoveredPack {
            manifest: shared::content::PackManifest {
                version: "1.2.3".to_string(),
                category,
                ..shared::content::PackManifest::synthesized(id)
            },
            path: std::path::PathBuf::from("/data/content").join(id),
            has_wasm,
            synthesized: false,
        };
        let discovered = [
            pack("abyss", PackCategory::ContentPack, true),
            pack("extra", PackCategory::ContentPack, true),
            pack("rustcraft", PackCategory::Core, false),
            pack("trap", PackCategory::Mod, true),
        ];
        let mut features = ActiveFeatures::all_default();
        features.enabled_packs = vec!["abyss".into(), "trap".into(), "ghost".into()];
        features
            .pack_versions
            .insert("ghost".to_string(), "0.9.0".to_string());
        let enabled = ["abyss".to_string(), "trap".to_string(), "ghost".to_string()];
        let mods = [("abyss", false), ("lobby", false), ("trap", true)];

        let lines = packs_answer(&discovered, Some(&enabled), &features, &mods);
        assert_eq!(
            lines,
            [
                "4 packs:",
                "abyss 1.2.3: on, mod running",
                "extra 1.2.3: off",
                "rustcraft 1.2.3: base game",
                "trap 1.2.3: on, mod disabled (/reload starts it again)",
                "ghost 0.9.0: on, not installed (its blocks, items and mobs are kept)",
                "lobby: network pack, mod running",
            ]
        );

        // a server that selects no pack runs every one: a pack with a mod not loaded says so
        let lines = packs_answer(&discovered, None, &features, &[]);
        assert_eq!(lines[2], "extra 1.2.3: on, mod not loaded");
    }

    #[test]
    fn reload_takes_no_argument() {
        assert_eq!(parse_command("reload"), Ok(Command::Reload));
        assert_eq!(parse_command("reload now"), Err(usage("reload")));
        assert_eq!(
            refusal("reload", true, false),
            Some("You must be an operator to use /reload".to_string())
        );
    }

    #[test]
    fn list_names_the_players_online() {
        assert_eq!(parse_command("list"), Ok(Command::List));
        assert_eq!(parse_command("list all"), Err(usage("list")));
        assert_eq!(list_players(vec!["steve"]), "1 player online: steve");
        assert_eq!(
            list_players(vec!["steve", "alex"]),
            "2 players online: alex, steve"
        );
    }
}
