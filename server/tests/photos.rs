//! The photos (`shared::world::photos`) on a server without a network (`server::testing`): a shot
//! of a camera in hand is printed on a paper of the inventory, and refused without one; a photo
//! used on a photo frame hangs over the empty frames around it, and falls when one of them
//! breaks.

use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Quat, Transform};
use server::modules::FeatureMessageRouter;
use server::testing::{send_input, tick_app};
use server::ServerWorldMap;
use shared::features::FeatureCodec;
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::blocks::HIT_MS;
use shared::players::constants::EYE_HEIGHT;
use shared::players::game_mode::GameMode;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::photos::{Film, PhotoRequest, PRINT_HEIGHT, PRINT_WIDTH};
use shared::world::{
    BlockData, BlockDirection, BlockId, ChunkMap, ItemId, ItemStack, ItemType, WorldRules,
};
use shared::MAX_INVENTORY_SLOTS;

const ID: u64 = 1;
/// The slot of the papers, past the hotbar's first.
const PAPER_SLOT: u32 = 9;

/// A stone floor whose top is at y = 0, the air loaded above it, and a player of `mode`
/// standing at the origin.
fn world(mode: GameMode) -> ServerWorldMap {
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 15, 31));
    chunks.fill_box(
        IVec3::new(-32, -16, -32),
        IVec3::new(31, 0, 31),
        BlockId::Stone,
    );
    chunks.take_changed_blocks();
    let mut world_map = ServerWorldMap {
        name: "photos".into(),
        chunks,
        ..Default::default()
    };
    let feet = Vec3::new(0.5, 1.0 + PLAYER_HEIGHT / 2.0, 0.5);
    let mut player = Player::new(ID, "Ada".into(), feet, Transform::default());
    player.game_mode = mode;
    world_map.players.insert(ID, player);
    world_map
}

fn stack(item_id: ItemId, nb: u32) -> ItemStack {
    ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb,
    }
}

fn map(app: &App) -> &ServerWorldMap {
    app.world().resource::<ServerWorldMap>()
}

fn player_mut(app: &mut App) -> &mut Player {
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .into_inner()
        .players
        .get_mut(&ID)
        .unwrap()
}

/// A player holding a camera in its first slot, with `paper` papers.
fn photographer(mode: GameMode, paper: u32) -> App {
    let mut app = tick_app(world(mode), 1);
    let inventory = &mut player_mut(&mut app).inventory;
    inventory.inner.insert(0, stack(ItemId::Camera, 1));
    if paper > 0 {
        inventory
            .inner
            .insert(PAPER_SLOT, stack(ItemId::Paper, paper));
    }
    app
}

/// The bytes of a JPEG of a print's size, as far as the server reads them: its frame header.
fn print_jpeg(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
    bytes.extend((height as u16).to_be_bytes());
    bytes.extend((width as u16).to_be_bytes());
    bytes.extend([0x03; 10]);
    bytes
}

/// Sends a shot of `jpeg` from the player's eyes, then lets a tick go by.
fn shoot(app: &mut App, jpeg: Vec<u8>) {
    let eye = map(app).players[&ID].eye_position();
    let request = PhotoRequest::Print {
        jpeg,
        film: Film::Silver,
        focal: 50,
        eye,
        rotation: Quat::IDENTITY,
    };
    let msg = request.encode().unwrap();
    assert!(FeatureMessageRouter::route(app.world_mut(), ID, &msg));
    app.update();
}

/// The photos of the player's inventory.
fn photos(app: &App) -> Vec<u32> {
    let inventory = &map(app).players[&ID].inventory;
    (0..MAX_INVENTORY_SLOTS)
        .filter_map(|slot| inventory.inner.get(&slot))
        .filter_map(|stack| match (stack.item_id, stack.item_type) {
            (ItemId::Photo, ItemType::Photo { id }) => Some(id),
            _ => None,
        })
        .collect()
}

fn paper(app: &App) -> u32 {
    let inventory = &map(app).players[&ID].inventory;
    inventory.inner.get(&PAPER_SLOT).map_or(0, |stack| stack.nb)
}

#[test]
fn a_shot_is_printed_on_a_paper_of_the_inventory_as_a_photo_of_its_own() {
    let mut app = photographer(GameMode::Survival, 3);
    shoot(&mut app, print_jpeg(PRINT_WIDTH, PRINT_HEIGHT));
    assert_eq!(photos(&app).len(), 1);
    assert_eq!(paper(&app), 2, "a paper was used");
    // the next shot, once the film wound on, is another print
    for _ in 0..120 {
        app.update();
    }
    shoot(&mut app, print_jpeg(PRINT_WIDTH, PRINT_HEIGHT));
    let printed = photos(&app);
    assert_eq!(printed.len(), 2);
    assert_ne!(printed[0], printed[1]);
}

#[test]
fn a_shot_is_not_printed_without_paper_camera_rule_or_a_readable_picture() {
    // no paper, outside creative
    let mut app = photographer(GameMode::Survival, 0);
    shoot(&mut app, print_jpeg(PRINT_WIDTH, PRINT_HEIGHT));
    assert!(photos(&app).is_empty(), "no paper");
    // creative prints without paper
    let mut app = photographer(GameMode::Creative, 0);
    shoot(&mut app, print_jpeg(PRINT_WIDTH, PRINT_HEIGHT));
    assert_eq!(photos(&app).len(), 1, "creative");
    // no camera in hand
    let mut app = photographer(GameMode::Survival, 3);
    player_mut(&mut app).inventory.inner.remove(&0);
    shoot(&mut app, print_jpeg(PRINT_WIDTH, PRINT_HEIGHT));
    assert!(photos(&app).is_empty(), "no camera");
    assert_eq!(paper(&app), 3);
    // a picture of another size
    let mut app = photographer(GameMode::Survival, 3);
    shoot(&mut app, print_jpeg(PRINT_WIDTH * 2, PRINT_HEIGHT));
    assert!(photos(&app).is_empty(), "another size");
    assert_eq!(paper(&app), 3);
    // the world's rule
    let mut app = photographer(GameMode::Survival, 3);
    let mut rules = WorldRules::default();
    assert!(rules.set("photography", false));
    app.insert_resource(rules);
    shoot(&mut app, print_jpeg(PRINT_WIDTH, PRINT_HEIGHT));
    assert!(photos(&app).is_empty(), "photography off");
    assert_eq!(paper(&app), 3);
}

#[test]
fn two_shots_at_once_make_one_print() {
    let mut app = photographer(GameMode::Survival, 3);
    shoot(&mut app, print_jpeg(PRINT_WIDTH, PRINT_HEIGHT));
    shoot(&mut app, print_jpeg(PRINT_WIDTH, PRINT_HEIGHT));
    assert_eq!(photos(&app).len(), 1);
    assert_eq!(paper(&app), 2);
}

/// The direction whose front faces +Z: toward a player south of the wall.
fn facing_south() -> BlockDirection {
    [
        BlockDirection::Front,
        BlockDirection::Right,
        BlockDirection::Back,
        BlockDirection::Left,
    ]
    .into_iter()
    .find(|direction| direction.offset() == IVec3::Z)
    .unwrap()
}

#[test]
fn a_photo_hangs_over_the_empty_frames_around_it_and_falls_when_one_breaks() {
    let mut app = photographer(GameMode::Survival, 3);
    shoot(&mut app, print_jpeg(PRINT_WIDTH, PRINT_HEIGHT));
    let photo = photos(&app)[0];
    // A wall of photo frames three across and two up, facing the player, 3 blocks north of it
    let facing = facing_south();
    let wall_z = -3;
    {
        let world_map = &mut app.world_mut().resource_mut::<ServerWorldMap>();
        for x in -1..=1 {
            for y in 1..=2 {
                world_map.chunks.set_block(
                    IVec3::new(x, y, wall_z),
                    BlockData::new(BlockId::PhotoFrame, facing),
                );
            }
        }
    }
    // The photo in hand, a right click on the frame in the middle of the bottom row
    let player = player_mut(&mut app);
    let slot = (0..MAX_INVENTORY_SLOTS)
        .find(|slot| {
            player
                .inventory
                .inner
                .get(slot)
                .is_some_and(|s| s.item_id == ItemId::Photo)
        })
        .unwrap();
    let held = player.inventory.inner.remove(&slot).unwrap();
    player.inventory.inner.insert(0, held);
    let eye = map(&app).players[&ID].position + Vec3::Y * EYE_HEIGHT;
    let target = Vec3::new(0.5, 1.5, wall_z as f32 + 1.0);
    let camera = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    let start = map(&app).players[&ID].last_input_processed;
    for time in 1..=3 {
        let inputs = match time {
            1 => [NetworkAction::RightClick].into_iter().collect(),
            _ => Default::default(),
        };
        send_input(
            &mut app,
            ID,
            PlayerFrameInput {
                time_ms: start + time * HIT_MS,
                delta_ms: HIT_MS,
                inputs,
                camera,
                ..Default::default()
            },
        );
        app.update();
    }
    let hung: Vec<_> = map(&app).photos.hung().copied().collect();
    assert_eq!(hung.len(), 1, "the photo hangs");
    assert_eq!(hung[0].id, photo);
    assert_eq!(
        (hung[0].width, hung[0].height),
        (3, 2),
        "over the whole wall"
    );
    assert_eq!(hung[0].facing, facing);
    assert!(photos(&app).is_empty(), "it left the hand");

    // A frame of the wall breaks: the photo falls, and the player picks it up or it lies there
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .chunks
        .remove_block(IVec3::new(1, 2, wall_z));
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(map(&app).photos.hung().count(), 0);
    let dropped = map(&app)
        .dropped_items
        .to_saved()
        .iter()
        .any(|item| item.stack.item_type == ItemType::Photo { id: photo });
    assert!(
        dropped || photos(&app).contains(&photo),
        "the photo is back"
    );
}
