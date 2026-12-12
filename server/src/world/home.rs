//! The signs and the beds (the bedrolls): what the signs say, where the players come back to,
//! and the night they sleep through. Both are kept in `places.ron`, in the folder of the world.
//!
//! A right click on a bed, either half of it, makes it the player's home (its foot,
//! `decor::bed_foot`), at any time, but where the air cannot be breathed (`WorldRules::vacuum`,
//! `docs/rfcs/space-living.md`): there it is not, and the player is told why. At night or in a thunderstorm the player also lies down in it
//! (`sleeping::lie_down`), unless a monster is near (`MONSTERS_NEAR`) or another player sleeps in
//! it; each one who lies down is told to all with how many sleep. A sleeper gets up beside the
//! bed with the jump or the sneak key (`sleeping::simulate_sleeping`), once its bed is broken,
//! when it is hurt, and at the end of the night or of the storm; it is gone once dead or left.
//!
//! The night passes once every player of the world sleeps, but the dead and the spectators of a
//! mini-game (`Mods::is_spectating`), and has slept for `SLEEP_MS`, their screens dark by then:
//! the time goes to the next dawn, the storm clears, they all get up and are wished a good
//! morning. A player whose bed is gone comes back at the spawn, and is told so.

use bevy::prelude::*;
use bevy_renet::RenetServer;
use serde::{Deserialize, Serialize};
use shared::{
    messages::{FullChatMessage, PlayerId, ServerToClientMessage, SIGN_LINES, SIGN_LINE_LENGTH},
    players::{
        blocks::aim,
        sleeping::{get_up, lie_down, Rest, SLEEP_MS},
        Player,
    },
    world::{decor::bed_foot, BlockId, WeatherKind},
    DAY_DURATION_IN_TICKS,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use super::data::ServerWorldMap;
use super::weather::ServerWeather;
use crate::init::{ServerLobby, ServerTime};
use crate::mods::Mods;
use crate::network::{commands::SERVER_AUTHOR, extensions::SendGameMessageExtension};

const PLACES_FILE: &str = "places.ron";
const MAX_SIGN_LENGTH: usize = SIGN_LINES * SIGN_LINE_LENGTH;

#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq)]
pub struct Places {
    pub signs: HashMap<IVec3, String>,
    /// The bedroll of each player, by name.
    pub bedrolls: HashMap<String, IVec3>,
    /// Where each player who typed `/spawnpoint` comes back to, its feet, by name: its bed, if
    /// it sleeps in one since, goes first.
    #[serde(default)]
    pub points: HashMap<String, [f32; 3]>,
    /// The paper map each frame of a map holds (`cartography`).
    #[serde(default)]
    pub frames: HashMap<IVec3, shared::world::cartography::MapId>,
    /// What each item frame and flower pot shows (`decor`).
    #[serde(default)]
    pub displays: HashMap<IVec3, shared::world::Shown>,
    /// The patterns of each banner that has some (`decor`).
    #[serde(default)]
    pub banners: HashMap<IVec3, shared::world::BannerPatterns>,
}

impl Places {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(PLACES_FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        ron::de::from_str(&text).unwrap_or_else(|err| {
            // Kept aside: the next change would write over it
            error!("Could not read {}: {err}", path.display());
            let _ = std::fs::rename(&path, path.with_extension("ron.corrupt"));
            Self::default()
        })
    }

    pub fn save(&self, dir: Option<&Path>) {
        let Some(dir) = dir else {
            return;
        };
        let written = ron::ser::to_string(self)
            .map_err(|err| err.to_string())
            .and_then(|text| {
                let part = dir.join("places.ron.part");
                std::fs::create_dir_all(dir)
                    .and_then(|()| std::fs::write(&part, text))
                    .and_then(|()| std::fs::rename(&part, dir.join(PLACES_FILE)))
                    .map_err(|err| err.to_string())
            });
        if let Err(err) = written {
            error!("Could not save the signs and the bedrolls: {err}");
        }
    }
}

/// What the players did with signs and bedrolls since the last tick, and who sleeps.
#[derive(Default, Debug)]
pub struct HomeEvents {
    pub read: Vec<(PlayerId, IVec3)>,
    pub slept: Vec<(PlayerId, IVec3)>,
    /// The frames of maps clicked, and the hotbar slots of the empty maps used
    /// (`cartography`).
    pub framed: Vec<(PlayerId, IVec3)>,
    pub drawn: Vec<(PlayerId, u32)>,
    /// The photo frames clicked (`photos`).
    pub photo_framed: Vec<(PlayerId, IVec3)>,
    /// The item frames and flower pots clicked (`decor`).
    pub displayed: Vec<(PlayerId, IVec3)>,
    /// Whether a frame, a pot, a banner or a sign changed since the decorations were sent.
    pub decorations_changed: bool,
    /// The players who were sent the decorations as they are.
    pub sent_decorations: HashSet<PlayerId>,
    /// What to tell a player in the chat, at the next tick (a bed gone at its respawn).
    pub notices: Vec<(PlayerId, String)>,
    /// The players asleep (`Player::sleeping`), and their health the tick before: one who lost
    /// some was hurt, and wakes up.
    sleepers: HashMap<PlayerId, u32>,
}

/// How near a monster keeps a player from sleeping, along the ground and up or down, as in
/// Minecraft.
const MONSTERS_NEAR: f32 = 8.0;
const MONSTERS_ABOVE_OR_BELOW: f32 = 5.0;

/// Why a player who clicked a bed does not lie down in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unrest {
    /// Neither night nor a thunderstorm.
    NotTired,
    /// A monster is near the bed.
    Monsters,
    /// Another player sleeps in it.
    Occupied,
}

impl Unrest {
    /// What the player is told.
    pub fn notice(self) -> &'static str {
        match self {
            Self::NotTired => "You can sleep only at night or during a thunderstorm",
            Self::Monsters => "You may not rest now: there are monsters nearby",
            Self::Occupied => "This bed is occupied",
        }
    }
}

/// What a player who uses a respawn beacon where the air cannot be breathed is told, its
/// respawn point set all the same.
pub const NO_AIR_HERE: &str = "No air here";

/// What a player who clicks a bed where the air cannot be breathed is told.
pub const NO_AIR_TO_SLEEP: &str = "You cannot sleep here: there is no air to breathe";

/// Whether the air over the block `pos` can be breathed, with the rule `vacuum` and the rooms
/// `rooms` (`rooms::breathable_at`).
pub fn air_breathed_at(
    world_map: &ServerWorldMap,
    vacuum: bool,
    rooms: Option<&super::rooms::Rooms>,
    pos: IVec3,
) -> bool {
    let over = pos.as_vec3() + Vec3::new(0.5, 1.5, 0.5);
    super::rooms::breathable_at(&world_map.chunks, vacuum, rooms, over)
}

/// Whether `id` may lie down in the bed whose foot is `foot`, at a time of rest (`may_rest`).
pub fn unrest(
    world_map: &ServerWorldMap,
    id: PlayerId,
    foot: IVec3,
    may_rest: bool,
) -> Option<Unrest> {
    if !may_rest {
        return Some(Unrest::NotTired);
    }
    if world_map
        .players
        .values()
        .any(|other| other.id != id && other.sleeping.is_some_and(|rest| rest.foot == foot))
    {
        return Some(Unrest::Occupied);
    }
    let centre = foot.as_vec3() + Vec3::splat(0.5);
    let monster = world_map.mobs.values().any(|mob| {
        mob.kind.is_hostile()
            && mob.position.xz().distance(centre.xz()) <= MONSTERS_NEAR
            && (mob.position.y - centre.y).abs() <= MONSTERS_ABOVE_OR_BELOW
    });
    monster.then_some(Unrest::Monsters)
}

/// Where `player` comes back to: where a mod asked (`ServerWorldMap::mod_spawns`), else its
/// bedroll, while it is there, else the point it chose (`Places::points`), else the spawn of the
/// world.
pub fn respawn_position(world_map: &ServerWorldMap, player: &Player) -> Vec3 {
    if let Some(&feet) = world_map.mod_spawns.get(&player.id) {
        return feet + Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    }
    let chosen = world_map.places.points.get(&player.name);
    let spawn = chosen.map_or(world_map.spawn, |feet| {
        Vec3::from_array(*feet) + Vec3::Y * player.height / 2.0
    });
    let Some(&pos) = world_map.places.bedrolls.get(&player.name) else {
        return spawn;
    };
    let chunk = shared::world::global_block_to_chunk_pos(&pos);
    let block = world_map.chunks.get_block(pos).map(|b| b.id);
    let gone = world_map.chunks.is_chunk_loaded(chunk)
        && !block.is_some_and(|id| id.is_bedroll() || id == BlockId::RespawnBeacon);
    if gone {
        return spawn;
    }
    // on top of a respawn beacon
    if block == Some(BlockId::RespawnBeacon) {
        return pos.as_vec3() + Vec3::new(0.5, 1.025 + player.height / 2.0, 0.5);
    }
    pos.as_vec3()
        + Vec3::new(
            0.5,
            shared::world::decor::BED_HEIGHT + 0.025 + player.height / 2.0,
            0.5,
        )
}

/// Brings the dead player `id` back where it respawns (`respawn_position`), as its click on
/// Respawn does; the mods are told. False when it is not connected, or alive.
pub fn respawn(world_map: &mut ServerWorldMap, id: PlayerId) -> bool {
    let Some(player) = world_map.players.get(&id) else {
        return false;
    };
    let spawn = respawn_position(world_map, player);
    // A home whose bed is gone is forgotten, and the player told
    let bed_gone = !world_map.mod_spawns.contains_key(&id)
        && world_map.places.bedrolls.contains_key(&player.name)
        && spawn == world_map.spawn;
    let name = player.name.clone();
    let Some(player) = world_map.players.get_mut(&id) else {
        return false;
    };
    if !player.is_dead() {
        return false;
    }
    if bed_gone {
        world_map.places.bedrolls.remove(&name);
        world_map.places.save(world_map.saved.as_deref());
        world_map.home.notices.push((
            id,
            "Your bed was missing: you come back at the spawn".into(),
        ));
    }
    let Some(player) = world_map.players.get_mut(&id) else {
        return false;
    };
    info!("Player {} respawns at {spawn}", player.name);
    // A death of this very tick, before the messages are read, left nothing behind yet
    world_map
        .dropped_items
        .drop_on_death(player, &mut rand::thread_rng());
    player.respawn(spawn);
    world_map
        .mod_events
        .push(crate::mods::ModEvent::Respawned(id));
    true
}

/// Writes `text` on the sign `player` looks at, and returns the answer for it.
pub fn write_sign(world_map: &mut ServerWorldMap, id: PlayerId, text: &str) -> String {
    let Some(player) = world_map.players.get(&id) else {
        return String::new();
    };
    let target = aim(
        &world_map.chunks,
        &player.camera_transform,
        &player.position,
        Default::default(),
        None,
    );
    let Some(target) = target.filter(|target| {
        target.block.id == BlockId::Sign
            && target.position.as_vec3().distance(player.position)
                <= shared::players::blocks::INTERACTION_DISTANCE + 1.0
    }) else {
        return "Look at a sign to write on it".to_string();
    };
    let text: String = text.trim().chars().take(MAX_SIGN_LENGTH).collect();
    if text.is_empty() {
        world_map.places.signs.remove(&target.position);
    } else {
        world_map.places.signs.insert(target.position, text);
    }
    world_map.places.save(world_map.saved.as_deref());
    // Everyone is sent the text, to draw it on the sign (`decor`)
    world_map.home.decorations_changed = true;
    "Written on the sign".to_string()
}

/// Writes `lines` on the sign at `at`, which the player `id` wrote in the editor: it must still be
/// a sign, within its reach. Control characters are left out, and each line cut to
/// `SIGN_LINE_LENGTH`; a sign without a word is empty again.
pub fn write_sign_lines(
    world_map: &mut ServerWorldMap,
    id: PlayerId,
    at: IVec3,
    lines: [String; SIGN_LINES],
) {
    let Some(player) = world_map.players.get(&id) else {
        return;
    };
    let reach = shared::players::blocks::INTERACTION_DISTANCE + 2.0;
    let is_sign = world_map.chunks.get_block(at).map(|b| b.id) == Some(BlockId::Sign);
    if !is_sign || (at.as_vec3() + Vec3::splat(0.5)).distance(player.position) > reach {
        return;
    }
    set_sign(world_map, at, &lines);
}

/// Writes `lines` on the sign at `at`, whoever does, as `write_sign_lines` keeps them.
pub fn set_sign(world_map: &mut ServerWorldMap, at: IVec3, lines: &[String; SIGN_LINES]) {
    let text = sign_text(lines);
    if text.is_empty() {
        world_map.places.signs.remove(&at);
    } else {
        world_map.places.signs.insert(at, text);
    }
    world_map.places.save(world_map.saved.as_deref());
    // Everyone is sent the text, to draw it on the sign (`decor`)
    world_map.home.decorations_changed = true;
}

/// The text kept for `lines`: each cleaned and cut, joined by line breaks, without the empty
/// lines at the end.
fn sign_text(lines: &[String; SIGN_LINES]) -> String {
    let lines: Vec<String> = lines
        .iter()
        .map(|line| {
            let kept: String = line
                .chars()
                .filter(|c| !c.is_control())
                .take(SIGN_LINE_LENGTH)
                .collect();
            kept.trim_end().to_string()
        })
        .collect();
    lines.join("\n").trim_end_matches('\n').to_string()
}

/// The lines of the text of a sign, as the editor shows them: a text written by `/sign` on one
/// line is wrapped between its words.
pub fn sign_lines(text: &str) -> [String; SIGN_LINES] {
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let length = line.chars().count();
            if length > 0 && length + 1 + word.chars().count() > SIGN_LINE_LENGTH {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
            // a word longer than a line is cut
            while line.chars().count() > SIGN_LINE_LENGTH {
                let rest: String = line.chars().skip(SIGN_LINE_LENGTH).collect();
                lines.push(line.chars().take(SIGN_LINE_LENGTH).collect());
                line = rest;
            }
        }
        lines.push(line);
    }
    std::array::from_fn(|index| lines.get(index).cloned().unwrap_or_default())
}

pub fn home_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut time: ResMut<ServerTime>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    (mut weather, mods, rules, rooms): (
        Option<ResMut<ServerWeather>>,
        Option<Res<Mods>>,
        Option<Res<shared::world::WorldRules>>,
        Option<Res<super::rooms::Rooms>>,
    ),
) {
    let rooms = rooms.as_deref();
    let vacuum = super::rules::rules_of(rules.as_deref()).vacuum;
    let world_map = world_map.as_mut();
    let mut notices = std::mem::take(&mut world_map.home.notices);
    // A sign placed or clicked opens its editor, which shows what it says
    for (id, at) in std::mem::take(&mut world_map.home.read) {
        let text = world_map.places.signs.get(&at).cloned().unwrap_or_default();
        let lines = sign_lines(&text);
        server.send_game_message(id, ServerToClientMessage::EditSign { at, lines });
    }
    let storm = weather
        .as_ref()
        .is_some_and(|weather| weather.kind == WeatherKind::Thunder);
    let night = is_night(world_map.day_tick(time.0));
    let may_rest = night || storm;
    let mut lay_down = Vec::new();
    for (id, pos) in std::mem::take(&mut world_map.home.slept) {
        let Some(player) = world_map.players.get(&id) else {
            continue;
        };
        let Some(block) = world_map.chunks.get_block(pos).copied() else {
            continue;
        };
        if player.sleeping.is_some() {
            continue;
        }
        // a respawn beacon sets the respawn point on it, anywhere, at any hour, and says when
        // there is no air to breathe there
        if block.id == BlockId::RespawnBeacon {
            let name = player.name.clone();
            let mut notice = String::new();
            if world_map.places.bedrolls.insert(name, pos) != Some(pos) {
                world_map.places.save(world_map.saved.as_deref());
                notice.push_str("Respawn point set. ");
            }
            if !air_breathed_at(world_map, vacuum, rooms, pos) {
                notice.push_str(NO_AIR_HERE);
            }
            if !notice.is_empty() {
                notices.push((id, notice.trim_end().to_string()));
            }
            continue;
        }
        let foot = bed_foot(pos, &block, |at| world_map.chunks.get_block(at).copied());
        // where the air cannot be breathed, the bed is no home
        if !air_breathed_at(world_map, vacuum, rooms, foot) {
            notices.push((id, NO_AIR_TO_SLEEP.to_string()));
            continue;
        }
        let name = player.name.clone();
        let mut notice = String::new();
        if world_map.places.bedrolls.insert(name.clone(), foot) != Some(foot) {
            world_map.places.save(world_map.saved.as_deref());
            notice.push_str("Respawn point set. ");
        }
        match unrest(world_map, id, foot, may_rest) {
            Some(why) => notice.push_str(why.notice()),
            None => {
                let rest = Rest::of_bed(&world_map.chunks, pos);
                let player = world_map.players.get_mut(&id);
                if let Some((player, rest)) = player.zip(rest) {
                    if lie_down(player, rest) {
                        world_map.home.sleepers.insert(id, player.health);
                        lay_down.push(name);
                        notice.push_str("Sleeping...");
                    }
                }
            }
        }
        if !notice.is_empty() {
            notices.push((id, notice.trim_end().to_string()));
        }
    }
    // A sign broken since, and another put in its place, starts empty; the players are told,
    // so that no text is left where it was
    let chunks = &world_map.chunks;
    let mut erased = false;
    for pos in chunks.changed_blocks() {
        if chunks.get_block(pos).map(|b| b.id) != Some(BlockId::Sign) {
            erased |= world_map.places.signs.remove(&pos).is_some();
        }
    }
    if erased {
        world_map.places.save(world_map.saved.as_deref());
        world_map.home.decorations_changed = true;
    }
    // Up again: hurt, or by day without a storm; gone once dead, left, or up by itself
    let mut sleepers = std::mem::take(&mut world_map.home.sleepers);
    let ServerWorldMap {
        players, chunks, ..
    } = world_map;
    sleepers.retain(|id, health| {
        let Some(player) = players.get_mut(id) else {
            return false;
        };
        if player.is_dead() {
            player.sleeping = None;
        }
        if player.sleeping.is_none() {
            return false;
        }
        let hurt = player.health < *health;
        *health = player.health;
        if hurt || !may_rest {
            get_up(player, chunks);
            return false;
        }
        true
    });
    world_map.home.sleepers = sleepers;
    // Every player must sleep, but the dead and the spectators
    let needed = lobby
        .players
        .keys()
        .filter(|&&id| !mods.as_ref().is_some_and(|mods| mods.is_spectating(id)))
        .filter_map(|id| world_map.players.get(id))
        .filter(|player| !player.is_dead())
        .count();
    let asleep = world_map.home.sleepers.len();
    for name in lay_down {
        let line = format!("{name} is sleeping ({asleep}/{needed})");
        for &id in lobby.players.keys() {
            notices.push((id, line.clone()));
        }
    }
    if night_passes(world_map, needed)
        // a night that stands still is not slept away
        && world_map.day_frozen_at.is_none()
    {
        // The night is the first half of a day: to the next dawn, that of the next day when
        // a storm is slept away by day
        let into_day = time.0 % DAY_DURATION_IN_TICKS;
        let skip = if into_day < DAY_DURATION_IN_TICKS / 2 {
            0
        } else {
            DAY_DURATION_IN_TICKS
        };
        time.0 = time.0 - into_day + skip + DAY_DURATION_IN_TICKS / 2;
        // All get up beside their beds
        let ServerWorldMap {
            players,
            chunks,
            home,
            ..
        } = world_map;
        for id in std::mem::take(&mut home.sleepers).into_keys() {
            if let Some(player) = players.get_mut(&id) {
                get_up(player, chunks);
            }
        }
        // A night slept away is not lived through
        for player in world_map.players.values_mut() {
            player.progress.night = None;
        }
        // And the storm is over, as in Minecraft
        if let Some(weather) = weather.as_mut().filter(|w| w.kind != WeatherKind::Clear) {
            weather.set(WeatherKind::Clear, &mut rand::thread_rng());
            for &id in lobby.players.keys() {
                server.send_game_message(id, ServerToClientMessage::WeatherSet(WeatherKind::Clear));
            }
        }
        for &id in lobby.players.keys() {
            server.send_game_message(id, ServerToClientMessage::TimeSet(time.0));
            notices.push((id, "Good morning!".into()));
        }
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    for (id, content) in notices {
        let message = FullChatMessage {
            author: SERVER_AUTHOR.to_string(),
            content,
            timestamp,
        };
        server.send_game_message(id, ServerToClientMessage::ChatMessage(message));
    }
}

/// Whether the night passes: some sleep, as many as the `needed` players, and every one of them
/// has slept `SLEEP_MS`, its screen dark.
fn night_passes(world_map: &ServerWorldMap, needed: usize) -> bool {
    let sleepers = &world_map.home.sleepers;
    !sleepers.is_empty()
        && sleepers.len() >= needed
        && sleepers.keys().all(|id| {
            world_map
                .players
                .get(id)
                .and_then(|player| player.sleeping)
                .is_some_and(|rest| rest.slept_ms >= SLEEP_MS)
        })
}

fn is_night(tick: u64) -> bool {
    tick % DAY_DURATION_IN_TICKS < DAY_DURATION_IN_TICKS / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_a_sign_are_kept_cut_and_given_back() {
        let lines = [
            "Home".to_string(),
            "of the\tbuilder".to_string(),
            "x".repeat(40),
            String::new(),
        ];
        let text = sign_text(&lines);
        assert_eq!(text, format!("Home\nof thebuilder\n{}", "x".repeat(30)));
        assert_eq!(
            sign_lines(&text),
            [
                "Home".to_string(),
                "of thebuilder".to_string(),
                "x".repeat(30),
                String::new()
            ]
        );
        assert_eq!(sign_text(&Default::default()), "");
        // a text of `/sign`, on one line, is wrapped between its words
        let long = "The way to the mine goes down past the old well and the lake";
        let wrapped = sign_lines(long);
        assert_eq!(wrapped[0], "The way to the mine goes down");
        assert_eq!(wrapped[1], "past the old well and the lake");
        assert!(wrapped
            .iter()
            .all(|line| line.chars().count() <= SIGN_LINE_LENGTH));
    }
    use crate::init::LobbyPlayer;
    use bevy::ecs::system::RunSystemOnce;
    use bevy_renet::renet::ConnectionConfig;
    use shared::players::progress::Achievement;
    use shared::players::Player;

    use shared::world::{decor::BED_HEAD, BlockData, BlockDirection, ChunkMap, ServerMob};

    /// The foot of the bed of the tests, its head toward -Z.
    const FOOT: IVec3 = IVec3::new(0, 1, 0);

    /// A world with a bed of two blocks at `FOOT` and the players `ids`, each at its own place
    /// near it, at the time `tick`.
    fn bedroom(ids: &[PlayerId], tick: u64) -> World {
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15)),
            ..Default::default()
        };
        // turned to the back, +Z, the foot toward the player: the head is at -Z
        let foot = BlockData::new(BlockId::Bedroll, BlockDirection::Back);
        world_map.chunks.set_block(FOOT, foot);
        world_map.chunks.set_block(
            FOOT + IVec3::NEG_Z,
            BlockData {
                level: BED_HEAD,
                ..foot
            },
        );
        let mut lobby = ServerLobby::default();
        for &id in ids {
            let name = format!("sleeper {id}");
            let at = FOOT.as_vec3() + Vec3::new(0.5, 1.0, 1.5);
            world_map
                .players
                .insert(id, Player::new(id, name.clone(), at, Transform::default()));
            lobby.players.insert(id, LobbyPlayer::new(name));
        }
        let mut world = World::new();
        world.insert_resource(world_map);
        world.insert_resource(lobby);
        world.insert_resource(ServerTime(tick));
        world.insert_resource(RenetServer::new(ConnectionConfig::default()));
        world
    }

    fn sleep(world: &mut World, id: PlayerId, at: IVec3) {
        world
            .resource_mut::<ServerWorldMap>()
            .home
            .slept
            .push((id, at));
        world.run_system_once(home_system).unwrap();
    }

    fn time(world: &World) -> u64 {
        world.resource::<ServerTime>().0
    }

    const NIGHT: u64 = 100;

    /// Each sleeper sleeps `ms` more, as its inputs would have it, then a tick passes.
    fn doze(world: &mut World, ms: u32) {
        for player in world.resource_mut::<ServerWorldMap>().players.values_mut() {
            if let Some(rest) = &mut player.sleeping {
                rest.slept_ms += ms;
            }
        }
        world.run_system_once(home_system).unwrap();
    }

    fn asleep(world: &World, id: PlayerId) -> bool {
        world.resource::<ServerWorldMap>().players[&id]
            .sleeping
            .is_some()
    }

    #[test]
    fn a_night_slept_away_passes_once_slept_long_enough_and_is_not_one_lived_through() {
        let mut world = bedroom(&[1], NIGHT);
        world
            .resource_mut::<ServerWorldMap>()
            .players
            .get_mut(&1)
            .unwrap()
            .watch_the_night(0);
        // the head of the bed sleeps as its foot, which becomes the home
        sleep(&mut world, 1, FOOT + IVec3::NEG_Z);
        assert!(asleep(&world, 1));
        {
            let world_map = world.resource::<ServerWorldMap>();
            let rest = world_map.players[&1].sleeping.unwrap();
            assert_eq!((rest.foot, rest.head), (FOOT, FOOT + IVec3::NEG_Z));
            // lying on the head of the bed
            let player = &world_map.players[&1];
            assert_eq!(
                player.position.floor().as_ivec3(),
                FOOT + IVec3::new(0, 1, -1)
            );
        }
        // the screen goes dark first: the night is still there
        doze(&mut world, SLEEP_MS - 100);
        assert_eq!(time(&world), NIGHT);
        assert!(asleep(&world, 1));
        doze(&mut world, 100);

        let dawn = time(&world);
        assert_eq!(dawn, DAY_DURATION_IN_TICKS / 2);
        assert!(!asleep(&world, 1), "up in the morning");
        let mut world_map = world.resource_mut::<ServerWorldMap>();
        assert!(world_map.home.sleepers.is_empty());
        assert_eq!(world_map.places.bedrolls["sleeper 1"], FOOT);
        let player = world_map.players.get_mut(&1).unwrap();
        // beside the bed, on the floor
        assert_eq!(
            player.position.y.floor() as i32,
            FOOT.y,
            "{}",
            player.position
        );
        player.watch_the_night(dawn);
        assert!(!player.progress.has(Achievement::Night));
    }

    #[test]
    fn a_bed_where_the_air_cannot_be_breathed_sets_no_home_unless_the_vacuum_is_off() {
        for vacuum in [true, false] {
            let mut world = bedroom(&[1], NIGHT);
            // a vault whose void lies below the bed
            let vault = shared::world::Vault::new(FOOT.y - 100, FOOT.y - 50).unwrap();
            world
                .resource_mut::<ServerWorldMap>()
                .chunks
                .set_vault(Some(vault));
            world.insert_resource(shared::world::WorldRules {
                vacuum,
                ..Default::default()
            });
            sleep(&mut world, 1, FOOT);
            let world_map = world.resource::<ServerWorldMap>();
            assert_eq!(
                world_map.places.bedrolls.contains_key("sleeper 1"),
                !vacuum,
                "vacuum {vacuum}"
            );
            assert_eq!(asleep(&world, 1), !vacuum, "vacuum {vacuum}");
        }
    }

    #[test]
    fn a_respawn_beacon_in_the_vacuum_sets_the_home_by_day_until_it_is_broken() {
        let day = DAY_DURATION_IN_TICKS / 2 + 10;
        let mut world = bedroom(&[1], day);
        let beacon = FOOT + IVec3::new(3, 0, 0);
        {
            let mut world_map = world.resource_mut::<ServerWorldMap>();
            world_map.chunks.set_block(
                beacon,
                BlockData::new(BlockId::RespawnBeacon, BlockDirection::Front),
            );
            // a vault whose void lies below the beacon
            let vault = shared::world::Vault::new(FOOT.y - 100, FOOT.y - 50).unwrap();
            world_map.chunks.set_vault(Some(vault));
        }
        world.insert_resource(shared::world::WorldRules::default());
        sleep(&mut world, 1, beacon);
        let world_map = world.resource::<ServerWorldMap>();
        assert_eq!(world_map.places.bedrolls["sleeper 1"], beacon);
        assert!(!asleep(&world, 1), "nobody lies down on a beacon");
        // the player comes back on top of it, and at the spawn once it is broken
        let back = respawn_position(world_map, &world_map.players[&1]);
        assert!(back.y > beacon.y as f32 + 1.0);
        assert!(back.distance(beacon.as_vec3()) < 3.0);
        let mut world_map = world.resource_mut::<ServerWorldMap>();
        world_map.chunks.remove_block(beacon);
        let back = respawn_position(&world_map, &world_map.players[&1]);
        assert_eq!(back, world_map.spawn);
    }

    #[test]
    fn by_day_a_bed_sets_the_home_but_nobody_sleeps() {
        let day = DAY_DURATION_IN_TICKS / 2 + 10;
        let mut world = bedroom(&[1], day);
        sleep(&mut world, 1, FOOT);
        assert_eq!(time(&world), day);
        let world_map = world.resource::<ServerWorldMap>();
        assert_eq!(world_map.places.bedrolls["sleeper 1"], FOOT);
        assert!(world_map.home.sleepers.is_empty());
        assert!(!asleep(&world, 1));
        assert_eq!(unrest(world_map, 1, FOOT, false), Some(Unrest::NotTired));
    }

    #[test]
    fn every_living_player_must_sleep_and_one_who_gets_up_keeps_the_night() {
        let mut world = bedroom(&[1, 2], NIGHT);
        sleep(&mut world, 1, FOOT);
        doze(&mut world, SLEEP_MS * 2);
        assert_eq!(time(&world), NIGHT, "one of two asleep");
        assert!(asleep(&world, 1));
        // the second one in the same bed: it is taken
        assert_eq!(
            unrest(world.resource::<ServerWorldMap>(), 2, FOOT, true),
            Some(Unrest::Occupied)
        );
        // the first one gets up by itself, as with the jump key
        {
            let mut world_map = world.resource_mut::<ServerWorldMap>();
            let world_map = world_map.as_mut();
            get_up(world_map.players.get_mut(&1).unwrap(), &world_map.chunks);
        }
        world.run_system_once(home_system).unwrap();
        assert!(world.resource::<ServerWorldMap>().home.sleepers.is_empty());

        // a dead player does not keep the others awake
        world
            .resource_mut::<ServerWorldMap>()
            .players
            .get_mut(&1)
            .unwrap()
            .health = 0;
        sleep(&mut world, 2, FOOT);
        doze(&mut world, SLEEP_MS);
        assert_eq!(time(&world), DAY_DURATION_IN_TICKS / 2);
    }

    #[test]
    fn a_sleeper_hurt_wakes_up() {
        let mut world = bedroom(&[1, 2], NIGHT);
        sleep(&mut world, 1, FOOT);
        doze(&mut world, 100);
        assert!(asleep(&world, 1));
        world
            .resource_mut::<ServerWorldMap>()
            .players
            .get_mut(&1)
            .unwrap()
            .hurt(2, shared::players::game_mode::DamageSource::Starvation);
        world.run_system_once(home_system).unwrap();
        assert!(!asleep(&world, 1));
        assert!(world.resource::<ServerWorldMap>().home.sleepers.is_empty());
    }

    #[test]
    fn the_morning_wakes_a_sleeper_who_slept_alone() {
        let mut world = bedroom(&[1, 2], NIGHT);
        sleep(&mut world, 1, FOOT);
        world.resource_mut::<ServerTime>().0 = DAY_DURATION_IN_TICKS / 2 + 1;
        world.run_system_once(home_system).unwrap();
        assert!(!asleep(&world, 1));
    }

    #[test]
    fn a_monster_near_the_bed_keeps_the_player_awake() {
        let mut world = bedroom(&[1], NIGHT);
        let near = FOOT.as_vec3() + Vec3::new(5.0, 0.0, 0.0);
        world
            .resource_mut::<ServerWorldMap>()
            .mobs
            .insert(7, ServerMob::new(shared::world::MobKind::Gnawer, near));
        sleep(&mut world, 1, FOOT);
        assert_eq!(time(&world), NIGHT);
        let world_map = world.resource::<ServerWorldMap>();
        assert_eq!(unrest(world_map, 1, FOOT, true), Some(Unrest::Monsters));
        // but the home is set
        assert_eq!(world_map.places.bedrolls["sleeper 1"], FOOT);
    }

    #[test]
    fn a_player_whose_bed_is_gone_comes_back_at_the_spawn_and_is_told() {
        let mut world = bedroom(&[1], NIGHT);
        let mut world_map = world.resource_mut::<ServerWorldMap>();
        world_map.places.bedrolls.insert("sleeper 1".into(), FOOT);
        let bed = respawn_position(&world_map, &world_map.players[&1]);
        assert!(bed.distance(FOOT.as_vec3()) < 2.0, "{bed}");
        world_map.chunks.remove_block(FOOT);
        world_map.players.get_mut(&1).unwrap().health = 0;
        assert!(respawn(&mut world_map, 1));
        assert_eq!(world_map.players[&1].position, world_map.spawn);
        assert!(!world_map.places.bedrolls.contains_key("sleeper 1"));
        assert_eq!(world_map.home.notices.len(), 1);
    }
}
