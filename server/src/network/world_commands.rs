//! The operators' commands that act on the world and its players: mobs (`/summon`, `/kill`),
//! players (`/effect`, `/heal`, `/clear`, `/enchant`, `/spawnpoint`), blocks (`/setblock`,
//! `/replace`, `/copy`, `/cut`, `/paste`, `/stack`, `/blueprint`, `/find`), and what is seen and
//! heard (`/explode`, `/lightning`, `/sound`, `/title`). Their syntax is in
//! `shared::commands::COMMANDS`; those that change blocks are edits of their author, which
//! `/undo` takes back (`crate::world_edit`).

use std::path::Path;

use bevy::math::{IVec3, Vec3};
use bevy_renet::RenetServer;
use rand::Rng;
use shared::commands::{
    effect_name, effect_named, enchantment_name, enchantment_named, may_summon, Coordinate,
    MOB_TRAITS, WAYS,
};
use shared::messages::{ItemRemoval, PlayerId, ServerToClientMessage};
use shared::players::accessories::accessory_slots;
use shared::players::effects::EffectKind;
use shared::players::game_mode::MAX_HEALTH;
use shared::players::hunger::MAX_FOOD;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::explosion::TNT_POWER;
use shared::world::hostiles::Difficulty;
use shared::world::world_edit::{
    is_blueprint_name, EditBox, EditOrder, Fill, Mask, Material, Shape,
};
use shared::world::{
    global_block_to_chunk_pos, to_global_pos, BlockId, ChunkMap, Enchantment, ItemId, ItemType,
    MobId, MobKind, ServerMob, WorldRules,
};
use shared::TICKS_PER_SECOND;

use super::commands::usage;
use super::extensions::SendGameMessageExtension;
use super::names;
use super::permissions::same_name;
use crate::init::ServerLobby;
use crate::mods::SOUND_RADIUS;
use crate::world::data::ServerWorldMap;
use crate::world::explosion::{explode, Blast};
use crate::world::saved_map::SavedMap;
use crate::world::weather::{show_strike, struck_block};
use crate::world_edit::{CellEdit, Origin};

/// The most mobs of a `/summon`.
pub const MOST_SUMMONED: u32 = 64;
/// How far `/kill` reaches when it names no radius, in blocks.
const KILL_RADIUS: u32 = 64;
/// The farthest `/find` looks, in blocks.
pub const FIND_RADIUS: u32 = 128;
/// How long an effect of `/effect` lasts when it names no time, in seconds.
const EFFECT_SECONDS: u32 = 60;
/// The most power of a `/explode`: three times a TNT's.
const MOST_POWER: u32 = 12;
/// How far in front of its author `/summon` puts a mob, in blocks, when it aims at no ground.
const SUMMON_AHEAD: f32 = 4.0;

/// Three coordinates of a command.
pub type Point = [Coordinate; 3];

/// What `/kill` takes away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Victims {
    /// Every mob but the bosses.
    All,
    Hostiles,
    Animals,
    Items,
    Kind(MobKind),
    /// The mob of this id, wherever it is.
    One(MobId),
}

/// What a mob of `/summon` is (`shared::commands::MOB_TRAITS`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Traits {
    pub baby: bool,
    pub tame: bool,
    pub still: bool,
}

/// What `/blueprint` does with the blueprints of the game folder, which the Architect mode of a
/// solo world shows in its library.
#[derive(Debug, Clone, PartialEq)]
pub enum BlueprintCommand {
    Save { name: String, corners: [Point; 2] },
    Load(String),
    List,
}

/// A command of this module, read.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldCommand {
    /// `/summon <mob> [count] [x] [y] [z] [baby|tame|still]`: in front of its author when it
    /// says no place.
    Summon {
        kind: MobKind,
        count: u32,
        at: Option<Point>,
        traits: Traits,
    },
    /// `/kill <all|hostiles|animals|items|mob|id> [radius] [tame]`: never a boss, a mob that has
    /// a rider or one tamed, but those of its author with `tame`, for a kind or an id only.
    Kill {
        victims: Victims,
        radius: u32,
        tame: bool,
    },
    /// `/effect <effect> [seconds] [level] [player]`, `/effect clear [player]` (no `effect`).
    Effect {
        effect: Option<EffectKind>,
        seconds: u32,
        level: u8,
        player: Option<String>,
    },
    /// `/heal [player]`
    Heal(Option<String>),
    /// `/clear <all|item> [player]`
    Clear {
        item: Option<ItemId>,
        player: Option<String>,
    },
    /// `/enchant <enchantment> [level]`: the item in the hand of its author, at the highest
    /// level when it names none.
    Enchant {
        enchantment: Enchantment,
        level: Option<u32>,
    },
    /// `/spawnpoint [x y z]`: where its author comes back to.
    SpawnPoint(Option<Point>),
    /// `/explode <x> <y> <z> [power]`
    Explode { at: Point, power: u32 },
    /// `/lightning <x> <z>`: on the highest block there.
    Lightning([Coordinate; 2]),
    /// `/sound <sound> [volume]`: heard from its author.
    Sound { name: String, volume: f32 },
    /// `/title <text>`: on every screen, what follows a `|` under it.
    Title(String),
    /// `/seed`
    Seed,
    /// `/find <block> [radius]`: the nearest one to its author.
    Find { block: BlockId, radius: u32 },
    /// `/setblock <x> <y> <z> <block>`
    SetBlock { at: Point, material: Material },
    /// `/replace <x1> <y1> <z1> <x2> <y2> <z2> <block> <block>`
    Replace {
        corners: [Point; 2],
        mask: Mask,
        material: Material,
    },
    /// `/copy` and `/cut <x1> <y1> <z1> <x2> <y2> <z2>`
    Copy { corners: [Point; 2], cut: bool },
    /// `/paste <x> <y> <z> [0|90|180|270] [keep_air|skip_air]`
    Paste {
        at: Point,
        turns: u8,
        skip_air: bool,
    },
    /// `/stack <x1> <y1> <z1> <x2> <y2> <z2> <way> <count>`
    Stack {
        corners: [Point; 2],
        step: IVec3,
        count: u16,
    },
    /// `/blueprint <save|load|list> ...`
    Blueprint(BlueprintCommand),
}

/// Where a command of this module runs.
pub struct Place<'a> {
    pub server: &'a mut RenetServer,
    pub lobby: &'a ServerLobby,
    pub world_map: &'a mut ServerWorldMap,
    pub rules: &'a WorldRules,
    pub seed: u32,
    pub game_folder: &'a Path,
    pub assets_folder: &'a Path,
}

fn coordinate(word: &str) -> Result<Coordinate, String> {
    Coordinate::parse(word).ok_or_else(|| format!("Invalid coordinate: {word}"))
}

fn point(words: &[&str]) -> Result<Point, String> {
    match words {
        [x, y, z] => Ok([coordinate(x)?, coordinate(y)?, coordinate(z)?]),
        _ => Err("Three coordinates are needed".to_string()),
    }
}

/// The number `word` writes, above 0, called `name` when it is wrong; `or` when there is none.
fn amount(word: Option<&&str>, name: &str, or: u32) -> Result<u32, String> {
    let Some(word) = word else {
        return Ok(or);
    };
    word.parse::<u32>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| format!("Invalid {name}: {word}"))
}

/// The name of the player that `words` write, from the `from`-th on: it may hold spaces, between
/// quotes or not.
fn name_from(words: &[&str], from: usize) -> Option<String> {
    let name = words.get(from..).unwrap_or_default().join(" ");
    let name = name.trim_matches('"').trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Reads the words of a command of this module, its name first: `None` when it is another's.
pub fn parse(words: &[&str]) -> Option<Result<WorldCommand, String>> {
    let (&name, args) = words.split_first()?;
    let read = match name {
        "summon" => summon_of(args),
        "kill" => kill_of(args),
        "effect" => effect_of(args),
        "heal" => Ok(WorldCommand::Heal(name_from(args, 0))),
        "clear" => clear_of(args),
        "enchant" => enchant_of(args),
        "spawnpoint" => match args {
            [] => Ok(WorldCommand::SpawnPoint(None)),
            [_, _, _] => point(args).map(|at| WorldCommand::SpawnPoint(Some(at))),
            _ => Err(usage(name)),
        },
        "explode" => match args {
            [x, y, z, rest @ ..] if rest.len() <= 1 => point(&[x, y, z]).and_then(|at| {
                let power = amount(rest.first(), "power", TNT_POWER as u32)?.min(MOST_POWER);
                Ok(WorldCommand::Explode { at, power })
            }),
            _ => Err(usage(name)),
        },
        "lightning" => match args {
            [x, z] => coordinate(x).and_then(|x| Ok(WorldCommand::Lightning([x, coordinate(z)?]))),
            _ => Err(usage(name)),
        },
        "sound" => match args {
            [sound] => Ok(WorldCommand::Sound {
                name: sound.to_string(),
                volume: 1.0,
            }),
            [sound, volume] => volume
                .parse::<f32>()
                .ok()
                .filter(|volume| (0.0..=4.0).contains(volume))
                .map(|volume| WorldCommand::Sound {
                    name: sound.to_string(),
                    volume,
                })
                .ok_or_else(|| format!("Invalid volume: {volume} (0 to 4)")),
            _ => Err(usage(name)),
        },
        "title" => match args {
            [] => Err(usage(name)),
            args => Ok(WorldCommand::Title(args.join(" "))),
        },
        "seed" => match args {
            [] => Ok(WorldCommand::Seed),
            _ => Err(usage(name)),
        },
        "find" => match args {
            [block, rest @ ..] if rest.len() <= 1 => names::block(block).and_then(|block| {
                let radius = amount(rest.first(), "radius", FIND_RADIUS)?.min(FIND_RADIUS);
                Ok(WorldCommand::Find { block, radius })
            }),
            _ => Err(usage(name)),
        },
        "setblock" => match args {
            [x, y, z, block] => point(&[x, y, z]).and_then(|at| {
                let material = names::material(block)?;
                Ok(WorldCommand::SetBlock { at, material })
            }),
            _ => Err(usage(name)),
        },
        "replace" | "copy" | "cut" | "stack" => boxed(name, args),
        "paste" => paste_of(args),
        "blueprint" => blueprint_of(args),
        _ => return None,
    };
    Some(read)
}

fn summon_of(args: &[&str]) -> Result<WorldCommand, String> {
    let [mob, rest @ ..] = args else {
        return Err(usage("summon"));
    };
    let kind = names::mob(mob)?;
    if !may_summon(kind) {
        return Err(match kind.is_giant() {
            true => format!("{mob} is a giant: /giant brings it"),
            false => format!("{mob} cannot be summoned"),
        });
    }
    // what it is comes last, whatever was left out before
    let traits_at = rest
        .iter()
        .position(|word| MOB_TRAITS.contains(word))
        .unwrap_or(rest.len());
    let (rest, named) = rest.split_at(traits_at);
    let mut traits = Traits::default();
    for word in named {
        match *word {
            "baby" => traits.baby = true,
            "tame" => traits.tame = true,
            "still" => traits.still = true,
            _ => return Err(usage("summon")),
        }
    }
    let count = amount(rest.first(), "count", 1)?;
    if count > MOST_SUMMONED {
        return Err(format!("At most {MOST_SUMMONED} at once"));
    }
    let at = match rest.len() {
        0 | 1 => None,
        4 => Some(point(&rest[1..])?),
        _ => return Err(usage("summon")),
    };
    if traits.baby && !kind.is_animal() {
        return Err(format!("{mob} has no young"));
    }
    if traits.tame && !kind.is_tameable() {
        return Err(format!("{mob} cannot be tamed"));
    }
    Ok(WorldCommand::Summon {
        kind,
        count,
        at,
        traits,
    })
}

fn kill_of(args: &[&str]) -> Result<WorldCommand, String> {
    let [who, rest @ ..] = args else {
        return Err(usage("kill"));
    };
    let (rest, tame) = match rest {
        [rest @ .., "tame"] => (rest, true),
        rest => (rest, false),
    };
    if rest.len() > 1 {
        return Err(usage("kill"));
    }
    let victims = match *who {
        "all" => Victims::All,
        "hostiles" => Victims::Hostiles,
        "animals" => Victims::Animals,
        "items" => Victims::Items,
        word => match word.parse() {
            Ok(id) => Victims::One(id),
            Err(_) => Victims::Kind(names::mob(word)?),
        },
    };
    match victims {
        // an id says which mob, wherever it is
        Victims::One(_) if !rest.is_empty() => return Err(usage("kill")),
        Victims::Kind(_) | Victims::One(_) => {}
        _ if tame => {
            return Err(format!(
                "/kill {who} always spares the tamed mobs: name a kind or an id with tame"
            ))
        }
        _ => {}
    }
    let radius = amount(rest.first(), "radius", KILL_RADIUS)?;
    Ok(WorldCommand::Kill {
        victims,
        radius,
        tame,
    })
}

fn effect_of(args: &[&str]) -> Result<WorldCommand, String> {
    let [effect, rest @ ..] = args else {
        return Err(usage("effect"));
    };
    if *effect == "clear" {
        return Ok(WorldCommand::Effect {
            effect: None,
            seconds: 0,
            level: 0,
            player: name_from(rest, 0),
        });
    }
    let effect = effect_named(effect).ok_or_else(|| format!("Unknown effect: {effect}"))?;
    let seconds = amount(rest.first(), "seconds", EFFECT_SECONDS)?;
    let level = amount(rest.get(1), "level", 1)?;
    Ok(WorldCommand::Effect {
        effect: Some(effect),
        // a day at most, which no count of ticks overflows
        seconds: seconds.min(24 * 3600),
        level: u8::try_from(level).unwrap_or(u8::MAX),
        player: name_from(rest, 2),
    })
}

fn clear_of(args: &[&str]) -> Result<WorldCommand, String> {
    let [item, rest @ ..] = args else {
        return Err(usage("clear"));
    };
    let item = match *item {
        "all" => None,
        item => Some(names::item(item)?),
    };
    Ok(WorldCommand::Clear {
        item,
        player: name_from(rest, 0),
    })
}

fn enchant_of(args: &[&str]) -> Result<WorldCommand, String> {
    let [enchantment, rest @ ..] = args else {
        return Err(usage("enchant"));
    };
    if rest.len() > 1 {
        return Err(usage("enchant"));
    }
    let enchantment = enchantment_named(enchantment)
        .ok_or_else(|| format!("Unknown enchantment: {enchantment}"))?;
    let level = match rest {
        [] => None,
        rest => Some(amount(rest.first(), "level", 1)?),
    };
    Ok(WorldCommand::Enchant { enchantment, level })
}

/// The commands that take a box, then words of their own.
fn boxed(name: &str, args: &[&str]) -> Result<WorldCommand, String> {
    if args.len() < 6 {
        return Err(usage(name));
    }
    let (corners, rest) = args.split_at(6);
    let corners = [point(&corners[..3])?, point(&corners[3..])?];
    match (name, rest) {
        ("copy", []) => Ok(WorldCommand::Copy {
            corners,
            cut: false,
        }),
        ("cut", []) => Ok(WorldCommand::Copy { corners, cut: true }),
        ("replace", [from, to]) => {
            let mask = match *from {
                "air" => Mask::Empty,
                from => Mask::Only(names::block(from)?),
            };
            let material = names::material(to)?;
            Ok(WorldCommand::Replace {
                corners,
                mask,
                material,
            })
        }
        ("stack", [way, count]) => {
            let step = step_of(way).ok_or_else(|| usage(name))?;
            let count = amount(Some(count), "count", 1)?;
            Ok(WorldCommand::Stack {
                corners,
                step,
                count: u16::try_from(count).unwrap_or(u16::MAX),
            })
        }
        _ => Err(usage(name)),
    }
}

/// The step toward one of `WAYS`: north is -z, east +x.
fn step_of(way: &str) -> Option<IVec3> {
    let steps = [
        IVec3::NEG_Z,
        IVec3::Z,
        IVec3::X,
        IVec3::NEG_X,
        IVec3::Y,
        IVec3::NEG_Y,
    ];
    let at = WAYS.iter().position(|known| *known == way)?;
    Some(steps[at])
}

fn paste_of(args: &[&str]) -> Result<WorldCommand, String> {
    let [x, y, z, rest @ ..] = args else {
        return Err(usage("paste"));
    };
    let at = point(&[x, y, z])?;
    let (mut turns, mut skip_air) = (0, false);
    for word in rest {
        match *word {
            "0" => turns = 0,
            "90" => turns = 1,
            "180" => turns = 2,
            "270" => turns = 3,
            "keep_air" => skip_air = false,
            "skip_air" => skip_air = true,
            _ => return Err(usage("paste")),
        }
    }
    Ok(WorldCommand::Paste {
        at,
        turns,
        skip_air,
    })
}

fn blueprint_of(args: &[&str]) -> Result<WorldCommand, String> {
    let named = |name: &str| match is_blueprint_name(name) {
        true => Ok(name.to_string()),
        false => Err(format!("Invalid name: {name}")),
    };
    let command = match args {
        ["list"] => BlueprintCommand::List,
        ["load", name] => BlueprintCommand::Load(named(name)?),
        ["save", name, corners @ ..] if corners.len() == 6 => BlueprintCommand::Save {
            name: named(name)?,
            corners: [point(&corners[..3])?, point(&corners[3..])?],
        },
        _ => return Err(usage("blueprint")),
    };
    Ok(WorldCommand::Blueprint(command))
}

/// The feet of `player`, which `~` counts from.
fn feet_of(player: &Player) -> Vec3 {
    player.position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

/// The cell `at` names, from the feet `feet`.
pub fn cell_of(at: Point, feet: Vec3) -> IVec3 {
    let [x, y, z] = at;
    Vec3::new(
        x.from(feet.x, false),
        y.from(feet.y, false),
        z.from(feet.z, false),
    )
    .floor()
    .as_ivec3()
}

/// The place `at` names, from the feet `feet`: a whole x or z is the middle of its block.
fn place_of(at: Point, feet: Vec3) -> Vec3 {
    let [x, y, z] = at;
    Vec3::new(
        x.from(feet.x, true),
        y.from(feet.y, false),
        z.from(feet.z, true),
    )
}

fn is_loaded(chunks: &ChunkMap, at: Vec3) -> bool {
    at.is_finite() && chunks.is_chunk_loaded(global_block_to_chunk_pos(&at.floor().as_ivec3()))
}

/// The player named `name`, or the author `author` when none is: its id.
fn target_of(
    place: &Place,
    author: PlayerId,
    name: &Option<String>,
) -> Result<(PlayerId, String), String> {
    let id = match name {
        None => Some(author),
        Some(name) => place
            .lobby
            .players
            .iter()
            .find(|(_, player)| same_name(&player.name, name))
            .map(|(id, _)| *id),
    };
    id.and_then(|id| Some((id, place.world_map.players.get(&id)?.name.clone())))
        .ok_or_else(|| format!("{} is not online", name.as_deref().unwrap_or("You")))
}

/// Runs `command` for the player `author`, and returns its answer: empty for an edit, whose
/// outcome is told once it ends.
pub fn run(place: &mut Place, author: PlayerId, command: WorldCommand) -> String {
    let Some(player) = place.world_map.players.get(&author) else {
        return String::new();
    };
    let feet = feet_of(player);
    match answer(place, author, feet, command) {
        Ok(answer) | Err(answer) => answer,
    }
}

fn answer(
    place: &mut Place,
    author: PlayerId,
    feet: Vec3,
    command: WorldCommand,
) -> Result<String, String> {
    let order = |world_map: &mut ServerWorldMap, order: EditOrder| {
        world_map.world_edit.order(author, order, Origin::Chat);
        Ok(String::new())
    };
    let area = |corners: [Point; 2]| {
        let [a, b] = corners.map(|corner| cell_of(corner, feet));
        EditBox::new(a, b)
    };
    match command {
        WorldCommand::Summon {
            kind,
            count,
            at,
            traits,
        } => summon(place.world_map, author, feet, (kind, count), at, traits),
        WorldCommand::Kill {
            victims: Victims::Items,
            radius,
            ..
        } => Ok(kill_items(place.world_map, feet, radius as f32)),
        WorldCommand::Kill {
            victims,
            radius,
            tame,
        } => kill(
            place.world_map,
            author,
            feet,
            (victims, radius as f32),
            tame,
        ),
        WorldCommand::Effect {
            effect,
            seconds,
            level,
            player,
        } => {
            let (id, name) = target_of(place, author, &player)?;
            let player = alive(place.world_map, id, &name)?;
            let Some(effect) = effect else {
                player.clear_effects();
                return Ok(format!("{name} has no effect any more"));
            };
            player.take_effect(effect, level, seconds * TICKS_PER_SECOND as u32);
            let effect = effect_name(effect);
            Ok(format!("Gave {effect} {level} to {name} for {seconds} s"))
        }
        WorldCommand::Heal(player) => {
            let (id, name) = target_of(place, author, &player)?;
            let player = alive(place.world_map, id, &name)?;
            player.health = MAX_HEALTH;
            player.food = MAX_FOOD;
            player.saturation = f32::from(MAX_FOOD);
            player.burning_ticks = 0;
            Ok(format!("Healed {name}"))
        }
        WorldCommand::Clear { item, player } => {
            let (id, name) = target_of(place, author, &player)?;
            let player = alive(place.world_map, id, &name)?;
            let mut taken = 0;
            // what it wears as accessories is taken by name only
            let kept = match item {
                None => accessory_slots(),
                Some(_) => 0..0,
            };
            player.inventory.inner.retain(|slot, stack| {
                let stays = kept.contains(slot) || item.is_some_and(|item| item != stack.item_id);
                if !stays {
                    taken += stack.nb;
                }
                stays
            });
            Ok(format!("Took {taken} items from {name}"))
        }
        WorldCommand::Enchant { enchantment, level } => {
            let player = alive(place.world_map, author, "You")?;
            let slot = player.hotbar_slot;
            let Some(stack) = player.inventory.inner.get_mut(&slot) else {
                return Err("Hold the item to enchant".to_string());
            };
            if !enchantment.fits(stack.item_id) {
                return Err(format!("This item does not take {}", enchantment.name()));
            }
            let level = level.unwrap_or(enchantment.max_level());
            let level = level.min(enchantment.max_level());
            let kind = stack.item_type;
            stack.item_type = ItemType::worked(
                kind.wear().unwrap_or(0),
                kind.enchantments().with(enchantment, level),
                kind.repairs(),
                kind.name(),
            );
            Ok(format!("{} on the item in hand", enchantment.title(level)))
        }
        WorldCommand::SpawnPoint(at) => {
            let to = at.map_or(feet, |at| place_of(at, feet));
            if !is_loaded(&place.world_map.chunks, to) {
                return Err("That place is not loaded".to_string());
            }
            let name = alive(place.world_map, author, "You")?.name.clone();
            // it takes the place of the player's bed
            let places = &mut place.world_map.places;
            places.bedrolls.remove(&name);
            places.points.insert(name, to.to_array());
            places.save(place.world_map.saved.as_deref());
            Ok(format!(
                "You come back at {:.1} {:.1} {:.1}",
                to.x, to.y, to.z
            ))
        }
        WorldCommand::Explode { at, power } => {
            let at = place_of(at, feet);
            if !is_loaded(&place.world_map.chunks, at) {
                return Err("That place is not loaded".to_string());
            }
            let blast = Blast {
                power: power as f32,
                ..Blast::tnt(at)
            };
            let mut rng = rand::thread_rng();
            let outcome = explode(place.world_map, place.rules, &blast, &mut rng);
            Ok(format!(
                "A blast of power {power}, {} blocks broken (/undo does not mend them)",
                outcome.broken.len()
            ))
        }
        WorldCommand::Lightning([x, z]) => {
            let (x, z) = (x.from(feet.x, false), z.from(feet.z, false));
            let (x, z) = (x.floor() as i32, z.floor() as i32);
            let at = struck_block(&place.world_map.chunks, x, z)
                .ok_or("Nothing to strike there: no block, or not loaded")?;
            let seed = rand::thread_rng().gen();
            show_strike(place.server, place.lobby, place.world_map, at, seed, None);
            Ok(format!("Lightning struck {} {} {}", at.x, at.y, at.z))
        }
        WorldCommand::Sound { name, volume } => {
            let known = sounds(place.assets_folder);
            if !known.is_empty() && !known.contains(&name) {
                return Err(format!("Unknown sound: {name}"));
            }
            let at = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
            let message = ServerToClientMessage::ModSound {
                name: name.clone(),
                at,
                volume,
            };
            for &id in place.lobby.players.keys() {
                let near = place
                    .world_map
                    .players
                    .get(&id)
                    .is_some_and(|player| player.position.distance(at) <= SOUND_RADIUS);
                if near {
                    place.server.send_game_message(id, message.clone());
                }
            }
            Ok(format!("Played {name}"))
        }
        WorldCommand::Title(text) => {
            let (title, subtitle) = text.split_once('|').unwrap_or((&text, ""));
            let message = ServerToClientMessage::ModTitle {
                title: title.trim().to_string(),
                subtitle: subtitle.trim().to_string(),
            };
            for &id in place.lobby.players.keys() {
                place.server.send_game_message(id, message.clone());
            }
            Ok("Title shown".to_string())
        }
        WorldCommand::Seed => Ok(format!("Seed: {}", place.seed)),
        WorldCommand::Find { block, radius } => {
            let found = find_blocks(&place.world_map.chunks, feet, radius as f32, 1, |id| {
                id == block
            });
            let name = block.name().unwrap_or_default();
            Ok(match found.first() {
                Some(at) => format!(
                    "The nearest {name} is at {} {} {}, {:.0} blocks away",
                    at.x,
                    at.y,
                    at.z,
                    (at.as_vec3() + 0.5).distance(feet)
                ),
                None => format!("No {name} within {radius} blocks"),
            })
        }
        WorldCommand::SetBlock { at, material } => {
            let at = cell_of(at, feet);
            let mut edit = CellEdit::default();
            edit.put(at, material.at(at));
            edit.complete();
            let edits = &mut place.world_map.world_edit;
            edits.order_cells(author, edit, Origin::Chat);
            Ok(String::new())
        }
        WorldCommand::Replace {
            corners,
            mask,
            material,
        } => {
            let edit = EditOrder::Fill {
                area: area(corners),
                shape: Shape::Cuboid,
                fill: Fill::Solid,
                material,
                mask,
            };
            order(place.world_map, edit)
        }
        WorldCommand::Copy { corners, cut } => order(
            place.world_map,
            EditOrder::Copy {
                area: area(corners),
                cut,
            },
        ),
        WorldCommand::Paste {
            at,
            turns,
            skip_air,
        } => order(
            place.world_map,
            EditOrder::Paste {
                at: cell_of(at, feet),
                turns,
                skip_air,
            },
        ),
        WorldCommand::Stack {
            corners,
            step,
            count,
        } => order(
            place.world_map,
            EditOrder::Stack {
                area: area(corners),
                step,
                count,
            },
        ),
        WorldCommand::Blueprint(command) => {
            let dir = place
                .game_folder
                .join(crate::vehicles::command::BLUEPRINTS_DIR);
            match command {
                BlueprintCommand::List => Ok(match blueprints(&dir) {
                    names if names.is_empty() => "No blueprint".to_string(),
                    names => format!("Blueprints: {}", names.join(", ")),
                }),
                BlueprintCommand::Load(name) => {
                    let text = std::fs::read_to_string(dir.join(format!("{name}.ron")))
                        .map_err(|_| format!("No blueprint is named {name}"))?;
                    let load = EditOrder::LoadBlueprint {
                        name,
                        part: 0,
                        parts: 1,
                        text,
                    };
                    order(place.world_map, load)
                }
                BlueprintCommand::Save { name, corners } => {
                    let area = area(corners);
                    let map = SavedMap::capture(&place.world_map.chunks, area.min, area.max)
                        .map_err(|err| format!("Could not save the blueprint: {err}"))?;
                    let file = dir.join(format!("{name}.ron"));
                    std::fs::create_dir_all(&dir)
                        .and_then(|()| std::fs::write(&file, map.to_ron()))
                        .map_err(|err| format!("Could not write the blueprint: {err}"))?;
                    Ok(format!(
                        "Saved the blueprint {name}, {} by {} by {}",
                        map.size.x, map.size.y, map.size.z
                    ))
                }
            }
        }
    }
}

/// The player `id`, called `name`, unless it is dead.
fn alive<'a>(
    world_map: &'a mut ServerWorldMap,
    id: PlayerId,
    name: &str,
) -> Result<&'a mut Player, String> {
    world_map
        .players
        .get_mut(&id)
        .filter(|player| !player.is_dead())
        .ok_or_else(|| format!("{name}: not alive in the world"))
}

/// The blueprints of the folder `dir` a box can be laid from, sorted: those of the vehicles, kept
/// there too, hold no box.
pub fn blueprints(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            let name = name.strip_suffix(".ron")?;
            let text = std::fs::read_to_string(file.path()).ok()?;
            (is_blueprint_name(name) && text.contains("size:")).then(|| name.to_string())
        })
        .collect();
    names.sort();
    names
}

/// The sounds of the assets folder `assets`, as the commands and the mods name them
/// (`mob/sheep/cry1` for `sounds/mob/sheep/cry1.ogg`), sorted: none on a server without its
/// assets.
pub fn sounds(assets: &Path) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, names: &mut Vec<String>) {
        for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(name) = file.file_name().into_string() else {
                continue;
            };
            if file.path().is_dir() {
                walk(&file.path(), &format!("{prefix}{name}/"), names);
            } else if let Some(name) = name.strip_suffix(".ogg") {
                names.push(format!("{prefix}{name}"));
            }
        }
    }
    let mut names = Vec::new();
    walk(&assets.join("sounds"), "", &mut names);
    names.sort();
    names
}

/// The cells within `radius` blocks of `from` whose block `wanted` wants, the nearest first,
/// `most` at most. Reads the chunks loaded only, and of those the ones that may hold one.
pub fn find_blocks(
    chunks: &ChunkMap,
    from: Vec3,
    radius: f32,
    most: usize,
    wanted: impl Fn(BlockId) -> bool,
) -> Vec<IVec3> {
    let low = global_block_to_chunk_pos(&(from - radius).floor().as_ivec3());
    let high = global_block_to_chunk_pos(&(from + radius).floor().as_ivec3());
    let mut found: Vec<(f32, IVec3)> = Vec::new();
    for x in low.x..=high.x {
        for y in low.y..=high.y {
            for z in low.z..=high.z {
                let chunk_pos = IVec3::new(x, y, z);
                let Some(chunk) = chunks.chunk(chunk_pos).filter(|chunk| {
                    chunk.may_hold(|cell| cell.is_some_and(|block| wanted(block.id)))
                }) else {
                    continue;
                };
                let cells = chunk.iter().filter(|(_, block)| wanted(block.id));
                found.extend(cells.filter_map(|(local, _)| {
                    let at = to_global_pos(&chunk_pos, &local);
                    let distance = (at.as_vec3() + 0.5).distance(from);
                    (distance <= radius).then_some((distance, at))
                }));
                // only the nearest are kept, so that a common block fills no memory
                if found.len() > most.max(1) * 64 {
                    keep_nearest(&mut found, most);
                }
            }
        }
    }
    keep_nearest(&mut found, most);
    found.into_iter().map(|(_, at)| at).collect()
}

fn keep_nearest(found: &mut Vec<(f32, IVec3)>, most: usize) {
    found.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.to_array().cmp(&b.1.to_array()))
    });
    found.truncate(most);
}

/// Puts `count` mobs of `kind` at `at`, or where the author aims, spread around when they are
/// several.
fn summon(
    world_map: &mut ServerWorldMap,
    author: PlayerId,
    feet: Vec3,
    (kind, count): (MobKind, u32),
    at: Option<Point>,
    traits: Traits,
) -> Result<String, String> {
    let player = alive(world_map, author, "You")?;
    let owner = traits.tame.then(|| player.name.clone());
    let camera = player.camera_transform;
    let chunks = &world_map.chunks;
    let place = match at {
        Some(at) => place_of(at, feet),
        None => ahead(chunks, camera.translation, camera.forward().as_vec3(), feet),
    };
    if !is_loaded(chunks, place) {
        return Err("That place is not loaded".to_string());
    }
    for index in 0..count {
        // a spiral, each a step from its neighbours; in the middle where a wall stands
        let angle = index as f32 * 2.4;
        let aside = Vec3::new(angle.cos(), 0.0, angle.sin()) * (index as f32).sqrt() * 1.2;
        let mut mob = match traits.baby {
            true => ServerMob::young(kind, place),
            false => ServerMob::new(kind, place),
        };
        let stand = |feet: Vec3| feet + Vec3::Y * (mob.height / 2.0 + 0.01);
        let size = Vec3::new(mob.width, mob.height, mob.depth);
        let free = |feet: Vec3| {
            let hitbox = bevy::math::bounding::Aabb3d::new(stand(feet), size / 2.0);
            is_loaded(&world_map.chunks, feet) && !world_map.chunks.check_collision_box(&hitbox)
        };
        mob.position = match free(place + aside) {
            true => stand(place + aside),
            false => stand(place),
        };
        mob.owner.clone_from(&owner);
        mob.pinned = traits.still;
        crate::mob::add_mob(&mut world_map.mobs, &mut world_map.changed_mobs, mob);
    }
    let mut answer = format!(
        "Summoned {count} {} at {:.0} {:.0} {:.0}",
        kind.name(),
        place.x.floor(),
        place.y.floor(),
        place.z.floor()
    );
    if kind.is_hostile() && world_map.difficulty == Difficulty::Peaceful {
        answer.push_str(", which a peaceful world sends away (/difficulty)");
    }
    Ok(answer)
}

/// Where a mob summoned without a place stands: the top of the ground aimed at, or a few blocks
/// ahead of the feet `feet`.
fn ahead(chunks: &ChunkMap, eyes: Vec3, look: Vec3, feet: Vec3) -> Vec3 {
    use shared::world::raycast::raycast_colliding_face;
    use shared::world::FaceDirectionExt;
    const AIM: f32 = 48.0;
    match raycast_colliding_face(chunks, eyes, look, AIM) {
        Some((at, _, face)) => {
            let cell = at + face.to_ivec3();
            cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5)
        }
        None => feet + look.with_y(0.0).normalize_or(Vec3::NEG_Z) * SUMMON_AHEAD,
    }
}

/// Takes away the items on the ground within `radius` of `from`.
fn kill_items(world_map: &mut ServerWorldMap, from: Vec3, radius: f32) -> String {
    let items = &mut world_map.dropped_items;
    let near: Vec<_> = items
        .ids()
        .into_iter()
        .filter(|id| {
            items
                .get(*id)
                .is_some_and(|item| item.position.distance(from) <= radius)
        })
        .collect();
    for &id in &near {
        items.remove(id, ItemRemoval::Gone);
    }
    format!("Took away {} items on the ground", near.len())
}

/// Takes away the `victims` within `radius` of `from`, without what they would leave: never a
/// boss, nor a mob that has a rider or an owner, but those of `author` when `tame`. The answer
/// counts those it spared, and says why.
fn kill(
    world_map: &mut ServerWorldMap,
    author: PlayerId,
    from: Vec3,
    (victims, radius): (Victims, f32),
    tame: bool,
) -> Result<String, String> {
    if let Victims::One(id) = victims {
        if !world_map.mobs.contains_key(&id) {
            return Err(format!("No mob has the id {id}"));
        }
    }
    let author = world_map.players.get(&author).map(|player| &player.name);
    let mut taken = Vec::new();
    let (mut bosses, mut ridden, mut mine, mut others) = (0, 0, 0, 0);
    for (&id, mob) in &world_map.mobs {
        let kind = mob.kind;
        let wanted = match victims {
            Victims::All => !kind.is_vehicle() && !kind.is_dummy(),
            Victims::Hostiles => kind.is_hostile(),
            Victims::Animals => kind.is_animal(),
            Victims::Kind(wanted) => kind == wanted,
            Victims::One(wanted) => id == wanted,
            Victims::Items => false,
        };
        let near = matches!(victims, Victims::One(_)) || mob.position.distance(from) <= radius;
        // what a player shot or cast is its own without being tamed: left to its flight
        let shot = kind.is_projectile() && mob.owner.is_some();
        if !wanted || !near || shot {
            continue;
        }
        let owned = mob.owner.as_ref().map(|owner| Some(owner) == author);
        if kind.is_boss() {
            bosses += 1;
        } else if mob.riders.iter().any(Option::is_some) {
            ridden += 1;
        } else if owned == Some(false) {
            others += 1;
        } else if owned == Some(true) && !tame {
            mine += 1;
        } else {
            taken.push(id);
        }
    }
    for id in &taken {
        world_map.mobs.remove(id);
        world_map.changed_mobs.remove(id);
        world_map.fireball_bursts.remove(id);
    }
    let hint = match victims {
        Victims::Kind(_) | Victims::One(_) => "add tame to take yours",
        _ => "/kill <mob> tame takes yours",
    };
    let spared: Vec<String> = [
        (mine, format!("tamed by you ({hint})")),
        (others, "tamed by other players".to_string()),
        (ridden, "with a rider".to_string()),
        (bosses, "boss".to_string()),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, why)| format!("{count} {why}"))
    .collect();
    let mut answer = format!("Took away {} mobs", taken.len());
    if !spared.is_empty() {
        let count = mine + others + ridden + bosses;
        answer.push_str(&format!(", spared {count}: {}", spared.join(", ")));
    }
    Ok(answer)
}

/// How `/enchant` names the enchantments that `item` takes.
pub fn enchantments_of(item: ItemId) -> Vec<String> {
    item.enchantments().map(enchantment_name).collect()
}

#[cfg(test)]
mod tests;
