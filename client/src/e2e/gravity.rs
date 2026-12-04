//! A gravity crystal on a ceiling, as a player sees it standing upside down under it: its gem
//! floating under its socket, glowing, motes of light falling toward the ceiling, and its hum.
//! The room is a chunk of the saved world, high in the sky; the player starts in the crystal's
//! field, which turns its gravity, and falls up onto the ceiling. With `UI_SNAPSHOTS=1`, the view
//! is saved by day, and at night with the shaders on, as `gravity_*`.

use bevy::prelude::*;
use shared::gravity::Gravity;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::signal::state;
use shared::world::{BlockData, BlockDirection, BlockId, Chunk};
use shared::CHUNK_SIZE;

use super::game::enter_world;
use super::harness::SERVER;
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::constants::{SAVE_PATH, VIDEO_SETTINGS_PATH};
use crate::player::CurrentPlayerMarker;
use crate::world::crystals::{CrystalHum, CrystalMote, Gem};
use crate::world::rendering::graphics::{GraphicsSettings, ShaderQuality};

/// The chunk of the room, in the sky over the spawn of the seed 42.
const ROOM_CHUNK: IVec3 = IVec3::new(0, 8, 0);
/// The y of the ceiling's slab.
const CEILING: i32 = 136;
/// The crystals under the ceiling, the first the one the player stands by.
const CRYSTALS: [IVec3; 2] = [IVec3::new(7, 135, 7), IVec3::new(12, 135, 3)];

/// The room: a slab of polished slate 12 blocks wide, the crystals held under it.
fn room() -> Chunk {
    let origin = ROOM_CHUNK * CHUNK_SIZE;
    let mut chunk = Chunk::new();
    let slate = BlockData::new(BlockId::PolishedSlate, BlockDirection::Front);
    for x in 2..14 {
        for z in 0..14 {
            chunk.set(IVec3::new(x, CEILING, z) - origin, slate);
        }
    }
    let crystal = BlockData {
        level: state::UP,
        ..BlockData::new(BlockId::GravityCrystal, BlockDirection::Front)
    };
    for cell in CRYSTALS {
        chunk.set(cell - origin, crystal);
    }
    chunk
}

fn local_player(w: &World) -> Player {
    w.try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap()
        .single(w)
        .unwrap()
        .clone()
}

fn count<C: Component>(w: &World) -> usize {
    w.try_query::<&C>().unwrap().iter(w).count()
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_player_under_a_crystal_on_a_ceiling_stands_on_it_upside_down_by_its_floating_gem() {
    let world = "Crystals";
    // 3 blocks south of the first crystal, in its field, a block under the ceiling
    let start = Vec3::new(7.5, CEILING as f32 - 2.5, 10.5);
    let folder = GameFolder::new()
        .with_peaceful_world(world)
        .with_player(world, "Tester", |player| player.position = start)
        .with_file(VIDEO_SETTINGS_PATH, "(render_distance: 6, clouds: Off)");
    // the folder of the chunks of a world (`CHUNKS_DIR` of the server)
    let chunks = folder.path().join(SAVE_PATH).join(world).join("chunks");
    std::fs::create_dir_all(&chunks).unwrap();
    server::write_chunk_in_region(&chunks, ROOM_CHUNK, &room()).unwrap();
    // its chunk file holds the blocks by the numbers of this process: `world.ron` names them
    let meta = folder.path().join(SAVE_PATH).join(world).join("world.ron");
    let names = &shared::content::content().block_names;
    let listed = std::fs::read_to_string(&meta).unwrap().replace(
        ", mobs: {}",
        &format!(", mobs: {{}}, block_names: Some({names:?})"),
    );
    std::fs::write(&meta, listed).unwrap();
    let mut h = enter_world(folder, world);

    // The crystal turns its gravity up: the player falls onto the ceiling, feet first
    h.wait_until("the player on the ceiling", SERVER, |w| {
        let player = local_player(w);
        player.gravity == Gravity::Up && player.on_ground
    });
    let player = local_player(h.world());
    let centre = CEILING as f32 - PLAYER_HEIGHT / 2.0;
    assert!((player.position.y - centre).abs() < 0.05, "{player:?}");

    // Each crystal has its gem, floating under its socket: a third of a block below the ceiling
    h.wait_until("the gems", SERVER, |w| count::<Gem>(w) == CRYSTALS.len());
    let gems: Vec<(IVec3, Vec3)> = {
        let w = h.world_mut();
        w.query::<(&Gem, &Transform)>()
            .iter(w)
            .map(|(gem, at)| (gem.crystal.cell, at.translation))
            .collect()
    };
    for (cell, at) in gems {
        assert!(CRYSTALS.contains(&cell), "{cell}");
        let below = CEILING as f32 - at.y;
        assert!(below > 0.4 && below < 0.7, "{cell}: {at}");
        assert!(
            at.xz().distance(cell.as_vec3().xz() + 0.5) < 1e-3,
            "{cell}: {at}"
        );
    }
    // Motes fall about them, within their fields, and the nearest hums
    h.wait_until("the motes and the hum", SERVER, |w| {
        count::<CrystalMote>(w) >= 4 && count::<CrystalHum>(w) >= 1
    });
    {
        let w = h.world_mut();
        for (_, at) in w.query::<(&CrystalMote, &Transform)>().iter(w) {
            let at = at.translation;
            assert!(at.y > CEILING as f32 - 4.0 && at.y < CEILING as f32, "{at}");
        }
    }

    if std::env::var_os("UI_SNAPSHOTS").is_some_and(|value| value == "1") {
        h.hide_the_view_model();
        // Looking at the first crystal, a little toward the ceiling, its "floor"
        let w = h.world_mut();
        let mut cameras = w.query::<&mut CameraController>();
        for mut camera in cameras.iter_mut(w) {
            camera.angle_x = 0.0;
            camera.angle_y = 0.25;
        }
        h.set_time("day");
        h.frames(40);
        h.snapshot("gravity_upside_down_day");
        h.set_time("night");
        h.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::High;
        h.frames(40);
        h.snapshot("gravity_upside_down_night");
    }
}
