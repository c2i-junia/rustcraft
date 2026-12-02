//! The signs and the beds (the bedrolls): what the signs say, where the players come back to,
//! and the night they sleep through. Both are kept in `places.ron`, in the folder of the world.
//!
//! A right click on a bed, either half of it, makes it the player's home (its foot,
//! `decor::bed_foot`), at any time. At night or in a thunderstorm the player also lies down,
//! unless a monster is near (`MONSTERS_NEAR`) or another player sleeps in it; it sleeps until it
//! walks away from the bed (`LEFT_BED`), dies or leaves. Once every living player sleeps, the
//! night is skipped to the dawn and the storm cleared; each one who lies down is told to all with
//! how many sleep. A player whose bed is gone comes back at the spawn, and is told so.

use bevy::prelude::*;
use bevy_renet::RenetServer;
use serde::{Deserialize, Serialize};
use shared::{
    messages::{FullChatMessage, PlayerId, ServerToClientMessage, SIGN_LINES, SIGN_LINE_LENGTH},
    players::{blocks::aim, Player},
    world::{decor::bed_foot, BlockId, WeatherKind},
    DAY_DURATION_IN_TICKS,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use super::data::ServerWorldMap;
use super::weather::ServerWeather;
use crate::init::{ServerLobby, ServerTime};
use crate::network::{commands::SERVER_AUTHOR, extensions::SendGameMessageExtension};

const PLACES_FILE: &str = "places.ron";
const MAX_SIGN_LENGTH: usize = SIGN_LINES * SIGN_LINE_LENGTH;

#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq)]
pub struct Places {
    pub signs: HashMap<IVec3, String>,
    /// The bedroll of each player, by name.
    pub bedrolls: HashMap<String, IVec3>,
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
    /// The item frames and flower pots clicked (`decor`).
    pub displayed: Vec<(PlayerId, IVec3)>,
    /// Whether a frame, a pot or a banner changed since the decorations were sent.
    pub decorations_changed: bool,
    /// The players who were sent the decorations as they are.
    pub sent_decorations: HashSet<PlayerId>,
    /// What to tell a player in the chat, at the next tick (a bed gone at its respawn).
    pub notices: Vec<(PlayerId, String)>,
    /// The players asleep, and the foot of the bed each sleeps in.
    sleeping: HashMap<PlayerId, IVec3>,
}

/// How near a monster keeps a player from sleeping, along the ground and up or down, as in
/// Minecraft.
const MONSTERS_NEAR: f32 = 8.0;
const MONSTERS_ABOVE_OR_BELOW: f32 = 5.0;
/// How far from the middle of the foot of its bed a sleeper may be before it is up again.
const LEFT_BED: f32 = 2.5;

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
        .home
        .sleeping
        .iter()
        .any(|(&other, &bed)| other != id && bed == foot)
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

/// Whether `player` is still in its bed, whose foot is `foot`: alive, near it, and the bed there.
fn still_in_bed(world_map: &ServerWorldMap, player: &Player, foot: IVec3) -> bool {
    let centre = foot.as_vec3() + Vec3::splat(0.5);
    !player.is_dead()
        && player.position.distance(centre) <= LEFT_BED
        && world_map
            .chunks
            .get_block(foot)
            .is_some_and(|block| block.id.is_bedroll())
}

/// Where `player` comes back to: where a mod asked (`ServerWorldMap::mod_spawns`), else its
/// bedroll, while it is there, else the spawn of the world.
pub fn respawn_position(world_map: &ServerWorldMap, player: &Player) -> Vec3 {
    if let Some(&feet) = world_map.mod_spawns.get(&player.id) {
        return feet + Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    }
    let Some(&pos) = world_map.places.bedrolls.get(&player.name) else {
        return world_map.spawn;
    };
    let chunk = shared::world::global_block_to_chunk_pos(&pos);
    let gone = world_map.chunks.is_chunk_loaded(chunk)
        && !world_map
            .chunks
            .get_block(pos)
            .is_some_and(|b| b.id.is_bedroll());
    if gone {
        return world_map.spawn;
    }
    pos.as_vec3() + Vec3::new(0.5, 0.4 + player.height / 2.0, 0.5)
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
    world_map.places.signs.insert(target.position, text);
    world_map.places.save(world_map.saved.as_deref());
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
    let text = sign_text(&lines);
    if text.is_empty() {
        world_map.places.signs.remove(&at);
    } else {
        world_map.places.signs.insert(at, text);
    }
    world_map.places.save(world_map.saved.as_deref());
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
    mut weather: Option<ResMut<ServerWeather>>,
) {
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
        let foot = bed_foot(pos, &block, |at| world_map.chunks.get_block(at).copied());
        let name = player.name.clone();
        let mut notice = String::new();
        if world_map.places.bedrolls.insert(name.clone(), foot) != Some(foot) {
            world_map.places.save(world_map.saved.as_deref());
            notice.push_str("Respawn point set. ");
        }
        match unrest(world_map, id, foot, may_rest) {
            Some(why) => notice.push_str(why.notice()),
            None => {
                world_map.home.sleeping.insert(id, foot);
                lay_down.push(name);
                notice.push_str("Sleeping...");
            }
        }
        notices.push((id, notice));
    }
    // A sign broken since, and another put in its place, starts empty
    let chunks = &world_map.chunks;
    for pos in chunks.changed_blocks() {
        if chunks.get_block(pos).map(|b| b.id) != Some(BlockId::Sign) {
            world_map.places.signs.remove(&pos);
        }
    }
    // Up again: gone, dead, away from the bed, or the bed broken; and everyone at dawn
    let mut sleeping = std::mem::take(&mut world_map.home.sleeping);
    sleeping.retain(|id, foot| {
        may_rest
            && lobby.players.contains_key(id)
            && world_map
                .players
                .get(id)
                .is_some_and(|player| still_in_bed(world_map, player, *foot))
    });
    world_map.home.sleeping = sleeping;
    // Every living player must sleep
    let awake_needed = lobby
        .players
        .keys()
        .filter(|id| world_map.players.get(id).is_some_and(|p| !p.is_dead()))
        .count();
    let asleep = world_map.home.sleeping.len();
    for name in lay_down {
        let line = format!("{name} is sleeping ({asleep}/{awake_needed})");
        for &id in lobby.players.keys() {
            notices.push((id, line.clone()));
        }
    }
    if asleep > 0
        && asleep >= awake_needed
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
        world_map.home.sleeping.clear();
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

    #[test]
    fn a_night_slept_away_is_skipped_and_is_not_one_lived_through() {
        let mut world = bedroom(&[1], NIGHT);
        world
            .resource_mut::<ServerWorldMap>()
            .players
            .get_mut(&1)
            .unwrap()
            .watch_the_night(0);
        // the head of the bed sleeps as its foot, which becomes the home
        sleep(&mut world, 1, FOOT + IVec3::NEG_Z);

        let dawn = time(&world);
        assert_eq!(dawn, DAY_DURATION_IN_TICKS / 2);
        let mut world_map = world.resource_mut::<ServerWorldMap>();
        assert_eq!(world_map.places.bedrolls["sleeper 1"], FOOT);
        let player = world_map.players.get_mut(&1).unwrap();
        player.watch_the_night(dawn);
        assert!(!player.progress.has(Achievement::Night));
    }

    #[test]
    fn by_day_a_bed_sets_the_home_but_nobody_sleeps() {
        let day = DAY_DURATION_IN_TICKS / 2 + 10;
        let mut world = bedroom(&[1], day);
        sleep(&mut world, 1, FOOT);
        assert_eq!(time(&world), day);
        let world_map = world.resource::<ServerWorldMap>();
        assert_eq!(world_map.places.bedrolls["sleeper 1"], FOOT);
        assert!(world_map.home.sleeping.is_empty());
        assert_eq!(unrest(world_map, 1, FOOT, false), Some(Unrest::NotTired));
    }

    #[test]
    fn every_living_player_must_sleep_and_one_who_walks_away_is_up_again() {
        let mut world = bedroom(&[1, 2], NIGHT);
        sleep(&mut world, 1, FOOT);
        assert_eq!(time(&world), NIGHT, "one of two asleep");
        // the second one in the same bed: it is taken
        assert_eq!(
            unrest(world.resource::<ServerWorldMap>(), 2, FOOT, true),
            Some(Unrest::Occupied)
        );
        // the first one walks away: up again
        world
            .resource_mut::<ServerWorldMap>()
            .players
            .get_mut(&1)
            .unwrap()
            .position += Vec3::X * 10.0;
        world.run_system_once(home_system).unwrap();
        assert!(world.resource::<ServerWorldMap>().home.sleeping.is_empty());

        // a dead player does not keep the others awake
        world
            .resource_mut::<ServerWorldMap>()
            .players
            .get_mut(&1)
            .unwrap()
            .health = 0;
        sleep(&mut world, 2, FOOT);
        assert_eq!(time(&world), DAY_DURATION_IN_TICKS / 2);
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
