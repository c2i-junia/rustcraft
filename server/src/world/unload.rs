//! Forgets the chunks that no player needs any more: the server would otherwise keep every chunk
//! a player ever came near, tens of thousands more at each walk with a large render distance.

use bevy::prelude::*;
use shared::world::{ChunkReach, MAX_REACH_MARGIN};
use shared::TICKS_PER_SECOND;

use crate::init::ServerTime;
use crate::world::data::ServerWorldMap;
use crate::world::writer::WorldWriter;

/// Game ticks between two looks for the chunks to forget: 5 seconds.
const UNLOAD_INTERVAL_TICKS: u64 = 5 * TICKS_PER_SECOND;

/// How many chunks beyond its render distance a player keeps its chunks on the server: more than
/// its client keeps (`UNLOAD_MARGIN`), so that a chunk is forgotten once no client has it, and
/// a player who turns back does not have the chunks read again at once. The widest a reach
/// knows its portals for (`MAX_REACH_MARGIN`).
pub(super) const KEPT_MARGIN: i32 = MAX_REACH_MARGIN;

/// Every `UNLOAD_INTERVAL_TICKS`, forgets the chunks beyond the reach of every player. A chunk
/// that changed since its last save stays until a save writes it; and none is forgotten while
/// the writer has saves to write, as its file could be read back before it is written.
///
/// Runs after the save, which is after the broadcast: the blocks that changed in the tick are
/// in `dirty_chunks` then.
pub fn unload_far_chunks_system(
    mut world_map: ResMut<ServerWorldMap>,
    writer: Res<WorldWriter>,
    time: Res<ServerTime>,
    mut last_unload: Local<u64>,
) {
    shared::perf_scope!("server.unload_chunks");
    if time.0.saturating_sub(*last_unload) < UNLOAD_INTERVAL_TICKS || !writer.is_idle() {
        return;
    }
    *last_unload = time.0;
    let world_map = world_map.as_mut();
    // A chunk the writer could not write is dirty again
    world_map.dirty_chunks.extend(writer.take_failed_chunks());
    let unloaded = unload_far_chunks(world_map);
    if unloaded > 0 {
        debug!("[{}] Unloaded {unloaded} chunks", world_map.name);
    }
}

/// Forgets the chunks of `world_map` beyond `KEPT_MARGIN` of the reach of every player
/// (`ChunkReach::kept`, the chunks around the twins of the portals it sees included) but those
/// not saved yet, and says how many.
pub(super) fn unload_far_chunks(world_map: &mut ServerWorldMap) -> usize {
    let reaches: Vec<ChunkReach> = world_map
        .players
        .values()
        .map(|player| {
            ChunkReach::of_player(
                player,
                world_map.render_distances.get(player.id),
                world_map.chunks.portals(),
            )
            .wells(world_map.chunks.wells())
            .bodies(world_map.chunks.bodies())
        })
        .chain(world_map.spawn_reach())
        .collect();
    let kept: Vec<_> = reaches
        .iter()
        .map(|reach| reach.kept(KEPT_MARGIN))
        .collect();
    let far: Vec<IVec3> = world_map
        .chunks
        .chunk_positions()
        .filter(|chunk| !world_map.dirty_chunks.contains(chunk))
        .filter(|chunk| !kept.iter().any(|kept| kept.contains(*chunk)))
        .collect();
    for chunk in &far {
        world_map.chunks.remove_chunk(*chunk);
    }
    // nothing of an ephemeral world is read back: its saved maps go into its chunks again
    if world_map.ephemeral {
        world_map.placed_maps.forgotten(&far);
    }
    far.len()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::sync::Mutex;

    use shared::players::Player;
    use shared::world::ChunkMap;
    use shared::CHUNK_SIZE;

    use super::*;

    const DISTANCE: i32 = 2;
    const KEPT: i32 = DISTANCE + KEPT_MARGIN;

    /// A world whose chunks span `-span..=span` along x, at y = 0, with a player at the origin
    /// whose render distance is `DISTANCE`.
    fn world(span: i32) -> ServerWorldMap {
        let mut map = ServerWorldMap {
            chunks: ChunkMap::default(),
            ..default()
        };
        for x in -span..=span {
            map.chunks
                .insert_chunk(IVec3::new(x, 0, 0), Default::default());
        }
        let player = Player::new(1, "PlayerOne".into(), Vec3::splat(0.5), default());
        map.render_distances
            .set(player.id, DISTANCE as u32, DISTANCE as u32);
        map.players.insert(player.id, player);
        map
    }

    fn loaded(map: &ServerWorldMap) -> Vec<i32> {
        let mut xs: Vec<i32> = map.chunks.chunk_positions().map(|c| c.x).collect();
        xs.sort();
        xs
    }

    #[test]
    fn the_chunks_beyond_the_reach_of_every_player_are_forgotten_but_those_not_saved() {
        let mut map = world(KEPT + 3);
        let unsaved = IVec3::new(-KEPT - 2, 0, 0);
        map.dirty_chunks.insert(unsaved);

        // Three chunks beyond the reach on each side, but the one not saved
        assert_eq!(unload_far_chunks(&mut map), 5);

        let mut kept: Vec<i32> = (-KEPT..=KEPT).collect();
        kept.insert(0, unsaved.x);
        assert_eq!(loaded(&map), kept);
    }

    #[test]
    fn the_chunks_around_the_spawn_of_an_ephemeral_world_are_kept_with_no_player() {
        for kept_at_spawn in [DISTANCE, 0] {
            let mut map = world(KEPT + 3);
            map.players.clear();
            map.spawn = Vec3::splat(0.5);
            map.kept_at_spawn = kept_at_spawn;
            unload_far_chunks(&mut map);
            let kept: Vec<i32> = if kept_at_spawn > 0 {
                (-KEPT..=KEPT).collect()
            } else {
                Vec::new()
            };
            assert_eq!(loaded(&map), kept);
        }
    }

    /// The sky wells sink the reach of a player down their columns: their chunks are kept as
    /// deep as the render distance, those beside them as the vertical render distance.
    #[test]
    fn the_chunks_down_a_well_are_kept_as_deep_as_the_render_distance() {
        use bevy::math::IVec2;
        use shared::world::{SkyWell, WellColumns};
        let mut map = ServerWorldMap::default();
        for y in -20..=0 {
            for x in [0, 4] {
                map.chunks
                    .insert_chunk(IVec3::new(x, y, 0), Default::default());
            }
        }
        let mut surfaces = vec![SkyWell::KEEP; 4];
        surfaces[0] = -256;
        map.chunks.set_wells(WellColumns::of(&[SkyWell {
            zones: Vec::new(),
            min: IVec2::ZERO,
            size: IVec2::new(2, 2),
            surfaces,
            veil: None,
        }]));
        let player = Player::new(1, "PlayerOne".into(), Vec3::splat(0.5), default());
        map.render_distances.set(player.id, 12, 12);
        map.players.insert(player.id, player);

        unload_far_chunks(&mut map);

        let lowest = |x: i32| {
            map.chunks
                .chunk_positions()
                .filter(|c| c.x == x)
                .map(|c| c.y)
                .min()
        };
        // 12 + KEPT_MARGIN down the well, 8 + KEPT_MARGIN beside it
        assert_eq!(lowest(0), Some(-12 - KEPT_MARGIN));
        assert_eq!(lowest(4), Some(-8 - KEPT_MARGIN));
    }

    #[test]
    fn a_second_player_keeps_the_chunks_around_it() {
        let mut map = world(KEPT + 3);
        let at = Vec3::new(((2 * KEPT + 1) * CHUNK_SIZE) as f32, 0.5, 0.5);
        let other = Player::new(2, "PlayerTwo".into(), at, default());
        map.render_distances
            .set(other.id, DISTANCE as u32, DISTANCE as u32);
        map.players.insert(other.id, other);

        unload_far_chunks(&mut map);

        // Its reach starts at KEPT + 1
        let kept: Vec<i32> = (-KEPT..=KEPT + 3).collect();
        assert_eq!(loaded(&map), kept);
    }

    #[test]
    fn the_server_keeps_the_chunks_around_the_twin_of_a_portal_within_reach() {
        use shared::world::{FaceDirection, Portal, PortalColor, PORTAL_VIEW_RADIUS};
        let mut map = world(KEPT + 1);
        let twin = IVec3::new(40, 0, 0);
        let around: Vec<i32> = (twin.x - PORTAL_VIEW_RADIUS - KEPT_MARGIN
            ..=twin.x + PORTAL_VIEW_RADIUS + KEPT_MARGIN)
            .collect();
        for x in around
            .iter()
            .copied()
            .chain([twin.x + PORTAL_VIEW_RADIUS + KEPT_MARGIN + 1])
        {
            map.chunks
                .insert_chunk(IVec3::new(x, 0, 0), Default::default());
        }
        for (color, chunk) in [(PortalColor::Blue, IVec3::X), (PortalColor::Orange, twin)] {
            map.chunks.portals_mut().insert(Portal {
                owner: 1,
                color,
                anchor: chunk * CHUNK_SIZE + IVec3::new(4, 4, 4),
                face: FaceDirection::PlusZ,
                up: FaceDirection::PlusY,
            });
        }

        // Within the view radius of the twin and the margin, as the player's own: the chunk
        // beyond, and the two beyond the player's reach, go
        assert_eq!(unload_far_chunks(&mut map), 3);
        let mut kept: Vec<i32> = (-KEPT..=KEPT).collect();
        kept.extend(&around);
        assert_eq!(loaded(&map), kept);

        // Closed, the portal keeps nothing
        map.chunks.portals_mut().remove(1, PortalColor::Orange);
        unload_far_chunks(&mut map);
        assert_eq!(loaded(&map), (-KEPT..=KEPT).collect::<Vec<_>>());
    }

    #[test]
    fn the_server_forgets_the_render_distance_of_an_approached_twin_once_left_with_the_margin() {
        use shared::world::{
            FaceDirection, Portal, PortalColor, MAX_PORTAL_APPROACH_RADIUS, PORTAL_VIEW_RADIUS,
        };
        // A player whose render distance is past the widest approach and the margin, its portal
        // approached
        let distance = MAX_PORTAL_APPROACH_RADIUS + KEPT_MARGIN;
        let mut map = world(0);
        map.render_distances
            .set(1, distance as u32, distance as u32);
        let twin = IVec3::new(60, 0, 0);
        let edge = twin.x + distance + KEPT_MARGIN;
        for x in twin.x - edge + twin.x..=edge + 1 {
            map.chunks
                .insert_chunk(IVec3::new(x, 0, 0), Default::default());
        }
        for (color, chunk) in [(PortalColor::Blue, IVec3::X), (PortalColor::Orange, twin)] {
            map.chunks.portals_mut().insert(Portal {
                owner: 1,
                color,
                anchor: chunk * CHUNK_SIZE + IVec3::new(4, 4, 4),
                face: FaceDirection::PlusZ,
                up: FaceDirection::PlusY,
            });
        }
        let twin_xs = |map: &ServerWorldMap| -> Vec<i32> {
            loaded(map).into_iter().filter(|x| *x > 30).collect()
        };
        let place = |map: &mut ServerWorldMap, chunk_x: i32| {
            map.players.get_mut(&1).unwrap().position =
                Vec3::new((chunk_x * CHUNK_SIZE) as f32 + 0.5, 0.5, 0.5);
        };

        // Approached: the whole render distance and the margin are kept, the chunk past them goes
        unload_far_chunks(&mut map);
        assert_eq!(
            twin_xs(&map),
            (twin.x - distance - KEPT_MARGIN..=edge).collect::<Vec<_>>()
        );

        // Away from the portal, within the widest approach and the margin: still kept
        place(&mut map, 1 - MAX_PORTAL_APPROACH_RADIUS - KEPT_MARGIN);
        unload_far_chunks(&mut map);
        assert_eq!(
            twin_xs(&map).len(),
            (2 * (distance + KEPT_MARGIN) + 1) as usize
        );

        // One chunk farther: only the view radius and the margin
        place(&mut map, -MAX_PORTAL_APPROACH_RADIUS - KEPT_MARGIN);
        unload_far_chunks(&mut map);
        let around = PORTAL_VIEW_RADIUS + KEPT_MARGIN;
        assert_eq!(
            twin_xs(&map),
            (twin.x - around..=twin.x + around).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_chunk_is_forgotten_while_the_writer_has_saves_to_write_nor_between_two_looks() {
        let (release, wait) = mpsc::channel::<()>();
        let wait = Mutex::new(wait);
        let writer = WorldWriter::spawn_with(move |_| {
            wait.lock().unwrap().recv().unwrap();
            Vec::new()
        })
        .unwrap();
        let mut app = App::new();
        app.insert_resource(world(KEPT + 1))
            .insert_resource(ServerTime(UNLOAD_INTERVAL_TICKS))
            .add_systems(Update, unload_far_chunks_system);
        let count = |app: &App| {
            app.world()
                .resource::<ServerWorldMap>()
                .chunks
                .chunk_positions()
                .count() as i32
        };
        assert!(writer
            .submit(crate::world::writer::SaveJob {
                meta: crate::world::format::WorldMeta::new(
                    "w".into(),
                    shared::world::WorldSeed(1),
                    0,
                    Default::default()
                ),
                players: Vec::new(),
                mods: Vec::new(),
                chunks: Vec::new(),
                numbers: Default::default(),
            })
            .is_ok());
        app.insert_resource(writer);

        app.update();
        assert_eq!(count(&app), 2 * KEPT + 3);

        release.send(()).unwrap();
        while !app.world().resource::<WorldWriter>().is_idle() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        app.update();
        assert_eq!(count(&app), 2 * KEPT + 1);

        // A chunk that comes back far away waits for the next look
        let far = IVec3::new(KEPT + 1, 0, 0);
        app.world_mut()
            .resource_mut::<ServerWorldMap>()
            .chunks
            .insert_chunk(far, Default::default());
        app.world_mut().resource_mut::<ServerTime>().0 += UNLOAD_INTERVAL_TICKS - 1;
        app.update();
        assert_eq!(count(&app), 2 * KEPT + 2);
        app.world_mut().resource_mut::<ServerTime>().0 += 1;
        app.update();
        assert_eq!(count(&app), 2 * KEPT + 1);
    }
}
