//! The photos of the server (`shared::world::photos`): it prints the shots of the cameras on
//! paper as photo items, tells what they show, hangs them on photo frames, and sends each
//! player the prints it holds and those hung near it.
//!
//! A world keeps its prints in its folder `photos`: `<id>.jpg`, the picture, as the client
//! sent it; `<id>.ron`, what it shows (`PhotoMeta`); and `hung.ron`, the prints on the frames.
//! A print is written once, when it is printed, and never changes. A world with no folder keeps
//! them in memory.

pub mod frames;
pub mod subjects;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::features::FeatureCodec;
use shared::messages::{FeatureMessage, PlayerId, ServerToClientMessage};
use shared::players::Player;
use shared::world::hostiles::line_of_sight;
use shared::world::meta::write_atomically;
use shared::world::photos::{
    bounded_focal, focal_fov, jpeg_size, HungPhoto, PhotoId, PhotoMeta, PhotoNews, PhotoRequest,
    PrintRefusal, MAX_PRINT_BYTES, PRINT_HEIGHT, PRINT_WIDTH,
};
use shared::world::{
    global_block_to_chunk_pos, BlockId, DroppedItem, ItemId, ItemStack, ItemType, WorldRules,
};
use shared::{DAY_DURATION_IN_TICKS, MAX_INVENTORY_SLOTS, MIDNIGHT_IN_DAY};

use crate::init::{RealtimeTick, ServerLobby, ServerTime};
use crate::modules::ServerModule;
use crate::network::dispatcher::FeatureSet;
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

const PHOTOS_DIR: &str = "photos";
const HUNG_FILE: &str = "hung.ron";

/// The fewest real-time ticks between two prints of a player: a print every 0.75 s at most.
const PRINT_COOLDOWN: u64 = 45;
/// A player is sent the prints hung within this many blocks of it.
const SEES_HUNG: f32 = 160.0;
/// The real-time ticks between two looks for the prints to send.
const SEND_EVERY: u64 = 20;
/// The most prints a player is sent at each look, so that a gallery does not hold the chunks.
const SENT_AT_ONCE: usize = 2;
/// How far from its eyes a player may say its camera was: a camera behind it in third person.
const CAMERA_LEEWAY: f32 = 8.0;
/// The most pictures of prints kept in memory, read from the folder again past them.
const KEPT_PICTURES: usize = 256;
/// How far the other players hear a shutter, in blocks.
const SHUTTER_HEARD: f32 = 24.0;

/// The prints of the world, the frames they hang on, and what the players were sent of them.
#[derive(Default, Debug)]
pub struct Photos {
    /// Whether the prints of the folder of the world were read.
    loaded: bool,
    next_id: PhotoId,
    metas: HashMap<PhotoId, PhotoMeta>,
    /// The pictures read or printed, by print. Those of a world with no folder stay for good.
    pictures: HashMap<PhotoId, Arc<Vec<u8>>>,
    /// The prints hung, by the frame at their lower left.
    hung: HashMap<IVec3, HungPhoto>,
    /// The shots the players asked to print since the last tick.
    pending: Vec<(PlayerId, PhotoRequest)>,
    /// The real-time tick of the last print of each player.
    last_print: HashMap<PlayerId, u64>,
    /// The prints each player was sent.
    sent: HashMap<PlayerId, HashSet<PhotoId>>,
    /// The players who were sent the hung prints as they are.
    sent_hung: HashSet<PlayerId>,
}

impl Photos {
    /// Reads what the folder of the world `dir` holds of the prints, once: what they show and
    /// where they hang. Their pictures are read when they are first sent.
    fn load(&mut self, dir: Option<&Path>) {
        if std::mem::replace(&mut self.loaded, true) {
            return;
        }
        let Some(folder) = dir.map(|dir| dir.join(PHOTOS_DIR)) else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(&folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let id = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| stem.parse::<PhotoId>().ok());
            let Some(id) = id.filter(|_| path.extension().is_some_and(|ext| ext == "ron")) else {
                continue;
            };
            let meta = std::fs::read_to_string(&path)
                .map_err(|err| err.to_string())
                .and_then(|text| ron::from_str::<PhotoMeta>(&text).map_err(|e| e.to_string()));
            match meta {
                Ok(meta) => {
                    self.metas.insert(id, meta);
                    self.next_id = self.next_id.max(id + 1);
                }
                Err(err) => error!("Could not read the print {}: {err}", path.display()),
            }
        }
        match std::fs::read_to_string(folder.join(HUNG_FILE)) {
            Ok(text) => match ron::from_str::<Vec<HungPhoto>>(&text) {
                Ok(hung) => self.hung = hung.into_iter().map(|h| (h.at, h)).collect(),
                Err(err) => error!("Could not read the hung prints: {err}"),
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => error!("Could not read the hung prints: {err}"),
        }
    }

    /// Prints `jpeg` with `meta` as a new print: its id. Written at once into the folder `dir`.
    fn print(&mut self, dir: Option<&Path>, jpeg: Vec<u8>, meta: PhotoMeta) -> PhotoId {
        let id = self.next_id;
        self.next_id += 1;
        if let Some(folder) = dir.map(|dir| dir.join(PHOTOS_DIR)) {
            let text = ron::ser::to_string_pretty(&meta, ron::ser::PrettyConfig::default())
                .unwrap_or_default();
            let written = std::fs::create_dir_all(&folder)
                .and_then(|()| write_atomically(&folder.join(format!("{id}.jpg")), &jpeg))
                .and_then(|()| {
                    write_atomically(&folder.join(format!("{id}.ron")), text.as_bytes())
                });
            if let Err(err) = written {
                error!("Could not save the print {id}: {err}");
            }
        }
        self.metas.insert(id, meta);
        self.pictures.insert(id, Arc::new(jpeg));
        id
    }

    /// The picture of the print `id`: kept, else read from the folder `dir`.
    fn picture(&mut self, dir: Option<&Path>, id: PhotoId) -> Option<Arc<Vec<u8>>> {
        if let Some(picture) = self.pictures.get(&id) {
            return Some(picture.clone());
        }
        let path: PathBuf = dir?.join(PHOTOS_DIR).join(format!("{id}.jpg"));
        let picture = match std::fs::read(&path) {
            Ok(bytes) => Arc::new(bytes),
            Err(err) => {
                error!("Could not read the print {}: {err}", path.display());
                return None;
            }
        };
        // A world on disk reads its pictures again: forget one at random past the bound
        if self.pictures.len() >= KEPT_PICTURES {
            if let Some(&old) = self.pictures.keys().next() {
                self.pictures.remove(&old);
            }
        }
        self.pictures.insert(id, picture.clone());
        Some(picture)
    }

    /// Writes the hung prints into the folder `dir`.
    fn save_hung(&self, dir: Option<&Path>) {
        let Some(folder) = dir.map(|dir| dir.join(PHOTOS_DIR)) else {
            return;
        };
        let mut hung: Vec<HungPhoto> = self.hung.values().copied().collect();
        hung.sort_by_key(|h| (h.at.x, h.at.y, h.at.z));
        let text = ron::ser::to_string_pretty(&hung, ron::ser::PrettyConfig::default())
            .unwrap_or_default();
        let written = std::fs::create_dir_all(&folder)
            .and_then(|()| write_atomically(&folder.join(HUNG_FILE), text.as_bytes()));
        if let Err(err) = written {
            error!("Could not save the hung prints: {err}");
        }
    }

    /// The prints hung on photo frames.
    pub fn hung(&self) -> impl Iterator<Item = &HungPhoto> {
        self.hung.values()
    }

    /// The print hung over the frame `at`, if any.
    fn hung_over(&self, at: IVec3) -> Option<HungPhoto> {
        self.hung
            .values()
            .find(|hung| hung.cells().any(|cell| cell == at))
            .copied()
    }
}

/// The id of the print of `stack`, if it is one.
pub fn photo_id(stack: &ItemStack) -> Option<PhotoId> {
    match (stack.item_id, stack.item_type) {
        (ItemId::Photo, ItemType::Photo { id }) => Some(id),
        _ => None,
    }
}

fn photo_stack(id: PhotoId) -> ItemStack {
    ItemStack {
        item_id: ItemId::Photo,
        item_type: ItemType::Photo { id },
        nb: 1,
    }
}

/// The day of the world and the hour of its clock (12 at noon) at the tick `time`.
fn day_and_hour(time: u64) -> (u64, f32) {
    let since_midnight = time + DAY_DURATION_IN_TICKS - MIDNIGHT_IN_DAY;
    let day = since_midnight / DAY_DURATION_IN_TICKS;
    let hour =
        (since_midnight % DAY_DURATION_IN_TICKS) as f32 / DAY_DURATION_IN_TICKS as f32 * 24.0;
    (day, hour)
}

/// Whether `player` holds a camera, in its main or its off hand.
fn holds_camera(player: &Player) -> bool {
    let main = player.inventory.in_hand(player.hotbar_slot);
    let off = player.inventory.off_hand();
    [main, off]
        .iter()
        .flatten()
        .any(|held| held.item == ItemId::Camera)
}

/// Takes a paper from `player`, from the last slot that holds one: whether there was one.
fn take_paper(player: &mut Player) -> bool {
    let slot = (0..MAX_INVENTORY_SLOTS).rev().find(|slot| {
        player
            .inventory
            .inner
            .get(slot)
            .is_some_and(|stack| stack.item_id == ItemId::Paper)
    });
    slot.is_some_and(|slot| player.inventory.remove_item_from_stack(slot, 1) == 1)
}

/// Gives `stack` to `id`: where it fits, else at its feet.
fn give(world_map: &mut ServerWorldMap, id: PlayerId, stack: ItemStack) {
    let Some(player) = world_map.players.get_mut(&id) else {
        return;
    };
    if player.inventory.add_item_to_inventory(stack) > 0 {
        world_map.dropped_items.drop_from_player(stack, player);
    }
}

fn send(server: &mut RenetServer, id: PlayerId, news: PhotoNews) {
    match news.encode() {
        Ok(msg) => server.send_game_message(id, ServerToClientMessage::Feature(msg)),
        Err(err) => error!("{err}"),
    }
}

/// Lets the players near `id` hear its shutter: it hears its own as it shoots.
fn shutter_heard(
    server: &mut RenetServer,
    lobby: &ServerLobby,
    world_map: &ServerWorldMap,
    id: PlayerId,
) {
    let Some(at) = world_map.players.get(&id).map(Player::eye_position) else {
        return;
    };
    let message = ServerToClientMessage::ModSound {
        name: "camera/shutter".to_string(),
        at,
        volume: 0.8,
    };
    for &other in lobby.players.keys() {
        let near = world_map
            .players
            .get(&other)
            .is_some_and(|player| player.position.distance(at) <= SHUTTER_HEARD);
        if other != id && near {
            server.send_game_message(other, message.clone());
        }
    }
}

/// Prints the shot `request` of the player `id`, or says why not.
fn print_shot(
    world_map: &mut ServerWorldMap,
    now: u64,
    time: u64,
    id: PlayerId,
    request: PhotoRequest,
) -> Result<PhotoId, PrintRefusal> {
    let PhotoRequest::Print {
        jpeg,
        film,
        focal,
        eye,
        rotation,
    } = request;
    let Some(player) = world_map.players.get(&id) else {
        return Err(PrintRefusal::NoCamera);
    };
    if player.is_dead() || !holds_camera(player) {
        return Err(PrintRefusal::NoCamera);
    }
    let last = world_map.photos.last_print.get(&id).copied();
    if last.is_some_and(|last| now < last + PRINT_COOLDOWN) {
        return Err(PrintRefusal::TooSoon);
    }
    if jpeg.len() > MAX_PRINT_BYTES || jpeg_size(&jpeg) != Some((PRINT_WIDTH, PRINT_HEIGHT)) {
        return Err(PrintRefusal::Unreadable);
    }
    // Where the camera was: near the eyes, a third-person camera behind them included
    let eyes = player.eye_position();
    let eye = if eye.is_finite() && eye.distance(eyes) <= CAMERA_LEEWAY {
        eye
    } else {
        eyes
    };
    let rotation = if rotation.is_finite() && rotation.is_normalized() {
        rotation
    } else {
        player.camera_transform.rotation
    };
    let focal = bounded_focal(focal);
    let chunks = &world_map.chunks;
    let seen = world_map
        .mobs
        .values()
        .filter(|mob| !mob.kind.is_projectile())
        .map(|mob| {
            (
                mob.kind.name(),
                mob.position,
                Vec3::new(mob.width, mob.height, mob.width),
            )
        });
    let seen: Vec<(String, Vec3, Vec3)> = seen.collect();
    let subjects = subjects::subjects(
        eye,
        rotation,
        focal_fov(f32::from(focal)),
        PRINT_WIDTH as f32 / PRINT_HEIGHT as f32,
        seen.iter().map(|(mob, centre, size)| subjects::Seen {
            mob,
            centre: *centre,
            size: *size,
        }),
        |from, to| line_of_sight(chunks, from, to),
    );
    let (day, hour) = day_and_hour(time);
    let meta = PhotoMeta {
        author: player.name.clone(),
        day,
        hour,
        at: eye.floor().as_ivec3(),
        focal,
        film,
        subjects,
    };
    let creative = player.game_mode.is_creative();
    let Some(player) = world_map.players.get_mut(&id) else {
        return Err(PrintRefusal::NoCamera);
    };
    if !creative && !take_paper(player) {
        return Err(PrintRefusal::NoPaper);
    }
    world_map.photos.last_print.insert(id, now);
    let photo = world_map
        .photos
        .print(world_map.saved.as_deref(), jpeg, meta);
    give(world_map, id, photo_stack(photo));
    Ok(photo)
}

/// Hangs the print held on the photo frame clicked, or takes back the one hung over it; drops
/// the prints whose frames were broken. Whether the hung prints changed.
fn hang_prints(world_map: &mut ServerWorldMap) -> bool {
    let mut changed = false;
    for (id, at) in std::mem::take(&mut world_map.home.photo_framed) {
        let Some(frame) = world_map
            .chunks
            .get_block(at)
            .filter(|block| block.id == BlockId::PhotoFrame)
        else {
            continue;
        };
        let Some(slot) = world_map.players.get(&id).map(|p| p.hotbar_slot) else {
            continue;
        };
        if let Some(hung) = world_map.photos.hung_over(at) {
            world_map.photos.hung.remove(&hung.at);
            give(world_map, id, photo_stack(hung.id));
            changed = true;
            continue;
        }
        let Some(player) = world_map.players.get_mut(&id) else {
            continue;
        };
        let Some(photo) = player.inventory.inner.get(&slot).and_then(photo_id) else {
            continue;
        };
        player.inventory.remove_item_from_stack(slot, 1);
        let photos = &world_map.photos;
        let chunks = &world_map.chunks;
        let hung = frames::hang(photo, at, frame.direction, |cell| {
            chunks.get_block(cell).is_some_and(|block| {
                block.id == BlockId::PhotoFrame && block.direction == frame.direction
            }) && photos.hung_over(cell).is_none()
        });
        world_map.photos.hung.insert(hung.at, hung);
        changed = true;
    }
    // A print whose frame was broken falls
    let broken: Vec<HungPhoto> = world_map
        .photos
        .hung
        .values()
        .filter(|hung| {
            hung.cells().any(|cell| {
                world_map
                    .chunks
                    .is_chunk_loaded(global_block_to_chunk_pos(&cell))
                    && world_map.chunks.get_block(cell).map(|b| b.id) != Some(BlockId::PhotoFrame)
            })
        })
        .copied()
        .collect();
    for hung in broken {
        world_map.photos.hung.remove(&hung.at);
        world_map.dropped_items.spawn(DroppedItem::new(
            photo_stack(hung.id),
            hung.centre(),
            Vec3::Y * 2.0,
        ));
        changed = true;
    }
    changed
}

/// The prints `player` holds: in its inventory, under its cursor and in the chest it has open.
fn held_prints(world_map: &ServerWorldMap, player: &Player) -> Vec<PhotoId> {
    let inventory = &player.inventory;
    let chest = inventory
        .open_chest
        .and_then(|at| world_map.chunks.container(at))
        .into_iter()
        .flat_map(|container| container.slots.iter().flatten());
    (0..MAX_INVENTORY_SLOTS)
        .filter_map(|slot| inventory.inner.get(&slot))
        .chain(inventory.floating.as_ref())
        .chain(chest)
        .filter_map(photo_id)
        .collect()
}

/// Prints the shots asked, hangs and takes back the prints on the frames, and sends each
/// player the prints it holds or may see hung.
pub fn photos_system(
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    tick: Res<RealtimeTick>,
    rules: Option<Res<WorldRules>>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
) {
    let world_map = world_map.as_mut();
    world_map.photos.load(world_map.saved.as_deref());
    let allowed = rules.is_none_or(|rules| rules.photography);

    for (id, request) in std::mem::take(&mut world_map.photos.pending) {
        let printed = if allowed {
            print_shot(world_map, tick.0, time.0, id, request)
        } else {
            Err(PrintRefusal::Off)
        };
        match printed {
            Ok(photo) => {
                send(&mut server, id, PhotoNews::Printed { id: photo });
                shutter_heard(&mut server, &lobby, world_map, id);
            }
            Err(refusal) => send(&mut server, id, PhotoNews::Refused(refusal)),
        }
    }

    if hang_prints(world_map) {
        world_map.photos.save_hung(world_map.saved.as_deref());
        world_map.photos.sent_hung.clear();
    }

    let players = &world_map.players;
    let photos = &mut world_map.photos;
    photos.sent.retain(|id, _| lobby.players.contains_key(id));
    photos.sent_hung.retain(|id| lobby.players.contains_key(id));
    photos.last_print.retain(|id, _| players.contains_key(id));
    let hung: Vec<HungPhoto> = photos.hung.values().copied().collect();
    for &id in lobby.players.keys() {
        if world_map.photos.sent_hung.insert(id) {
            send(&mut server, id, PhotoNews::Hung(hung.clone()));
        }
    }
    // The prints just printed are sent at once, the others at each look
    let looks = tick.0.is_multiple_of(SEND_EVERY);
    for &id in lobby.players.keys() {
        let Some(player) = world_map.players.get(&id) else {
            continue;
        };
        let held = held_prints(world_map, player);
        let fresh = held.iter().any(|photo| {
            !world_map
                .photos
                .sent
                .get(&id)
                .is_some_and(|s| s.contains(photo))
        });
        if !looks && !fresh {
            continue;
        }
        let near = hung
            .iter()
            .filter(|hung| hung.centre().distance(player.position) <= SEES_HUNG)
            .map(|hung| hung.id);
        let wanted: Vec<PhotoId> = held.into_iter().chain(near).collect();
        let dir = world_map.saved.clone();
        let photos = &mut world_map.photos;
        let mut sent_now = 0;
        for photo in wanted {
            if sent_now >= SENT_AT_ONCE {
                break;
            }
            if photos
                .sent
                .get(&id)
                .is_some_and(|sent| sent.contains(&photo))
            {
                continue;
            }
            let (Some(meta), Some(jpeg)) = (
                photos.metas.get(&photo).cloned(),
                photos.picture(dir.as_deref(), photo),
            ) else {
                // A print lost: never asked again
                photos.sent.entry(id).or_default().insert(photo);
                continue;
            };
            photos.sent.entry(id).or_default().insert(photo);
            let jpeg = jpeg.as_ref().clone();
            send(
                &mut server,
                id,
                PhotoNews::Print {
                    id: photo,
                    jpeg,
                    meta,
                },
            );
            sent_now += 1;
        }
    }
}

/// The photos: their messages, and their systems' set (`photos_system`), always on: the world
/// rule `photography` stops the prints.
pub struct PhotosModule;

impl ServerModule for PhotosModule {
    fn id(&self) -> &'static str {
        "photos"
    }

    fn sets(&self) -> &'static [FeatureSet] {
        &[FeatureSet::Photos]
    }

    fn build(&self, app: &mut App) {
        crate::modules::gate_sets(app, self.sets(), self.feature());
    }

    fn handle_feature_message(
        &self,
        client_id: u64,
        msg: &FeatureMessage,
        world: &mut World,
    ) -> bool {
        if msg.feature != PhotoRequest::FEATURE {
            return false;
        }
        match PhotoRequest::decode(msg) {
            Ok(request) => {
                if let Some(mut world_map) = world.get_resource_mut::<ServerWorldMap>() {
                    world_map.photos.pending.push((client_id, request));
                }
            }
            Err(err) => debug!("Client {client_id}: {err}"),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prints_are_saved_and_read_back_with_their_ids_and_frames() {
        let dir = tempfile::tempdir().unwrap();
        let mut photos = Photos {
            loaded: true,
            ..Default::default()
        };
        let meta = PhotoMeta {
            author: "Ada".into(),
            day: 3,
            ..Default::default()
        };
        let first = photos.print(Some(dir.path()), vec![1, 2, 3], meta.clone());
        let second = photos.print(Some(dir.path()), vec![4, 5], meta.clone());
        assert_ne!(first, second);
        let hung = HungPhoto {
            id: second,
            at: IVec3::new(4, 64, -2),
            facing: shared::world::BlockDirection::Back,
            width: 3,
            height: 2,
        };
        photos.hung.insert(hung.at, hung);
        photos.save_hung(Some(dir.path()));

        let mut read = Photos::default();
        read.load(Some(dir.path()));
        assert_eq!(read.metas.get(&first), Some(&meta));
        assert_eq!(
            read.picture(Some(dir.path()), second).as_deref(),
            Some(&vec![4, 5])
        );
        assert_eq!(read.hung_over(IVec3::new(5, 65, -2)), Some(hung));
        // the next print takes an id of its own
        let third = read.print(Some(dir.path()), vec![6], meta);
        assert!(third != first && third != second);
    }

    #[test]
    fn a_world_without_a_folder_keeps_its_prints_in_memory() {
        let mut photos = Photos::default();
        photos.load(None);
        let id = photos.print(None, vec![7; 4], PhotoMeta::default());
        assert_eq!(photos.picture(None, id).as_deref(), Some(&vec![7; 4]));
    }

    #[test]
    fn the_hours_of_a_print_follow_the_clock_of_the_day() {
        let (day, midnight) = day_and_hour(10 * DAY_DURATION_IN_TICKS + MIDNIGHT_IN_DAY);
        let (same_day, noon) = day_and_hour(10 * DAY_DURATION_IN_TICKS + shared::NOON_IN_DAY);
        assert_eq!(day, same_day);
        assert!(midnight.abs() < 1e-3 && (noon - 12.0).abs() < 1e-3);
        let (next, _) = day_and_hour(11 * DAY_DURATION_IN_TICKS + MIDNIGHT_IN_DAY);
        assert_eq!(next, day + 1);
    }
}
