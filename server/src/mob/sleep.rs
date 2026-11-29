//! Far mobs sleep. A mob farther than `MOB_SIMULATION_DISTANCE` chunks from every player, along
//! x and z, and outside the areas of the twins of the portals the players see, does nothing:
//! no step, no path, no push, no mate, no thought of a mod. Which mobs are awake is worked out
//! once per tick (`wake_system`, first of the mob systems), from the chunk columns around the
//! players, so that the systems after it go through the awake ones only (`AwakeMobs`) instead
//! of every mob of the world.
//!
//! A sleeping animal still ages, slowly: every `SLEEP_TICK_INTERVAL` ticks its timers (growing
//! up, love, the wait before it breeds again) go down by as many ticks, so that a young one
//! left behind is grown when the player comes back. It looks for no mate.
//!
//! A world with no player has none of this: every mob is awake, as before, the terrain under it
//! being what keeps it still (`is_terrain_loaded`). The projectiles and the boss are always
//! awake, their own systems flying and fighting them.

use std::collections::{HashMap, HashSet};

use bevy::math::{IVec2, Vec3};
use bevy::prelude::*;
use shared::{
    players::movement::is_terrain_loaded,
    world::{world_position_to_chunk_position, ChunkReach, MobId, ServerMob, TwinArea},
    MOB_SIMULATION_DISTANCE,
};

use crate::init::ServerTime;
use crate::world::data::ServerWorldMap;

/// A sleeping animal ages once in this many ticks, by as many ticks.
pub const SLEEP_TICK_INTERVAL: u64 = 20;

/// The mobs awake in this tick (`wake_system`): every mob until it ran, and in a world with no
/// player.
#[derive(Default)]
pub struct AwakeMobs(Option<Vec<MobId>>);

impl AwakeMobs {
    /// The mobs of `mobs` that are awake, with their ids.
    pub fn iter<'a>(
        &'a self,
        mobs: &'a HashMap<MobId, ServerMob>,
    ) -> Box<dyn Iterator<Item = (MobId, &'a ServerMob)> + 'a> {
        match &self.0 {
            None => Box::new(mobs.iter().map(|(&id, mob)| (id, mob))),
            Some(ids) => Box::new(
                ids.iter()
                    .filter_map(|&id| mobs.get(&id).map(|mob| (id, mob))),
            ),
        }
    }

    /// Calls `f` on each mob of `mobs` that is awake.
    pub fn for_each_mut(
        &self,
        mobs: &mut HashMap<MobId, ServerMob>,
        mut f: impl FnMut(MobId, &mut ServerMob),
    ) {
        match &self.0 {
            None => {
                for (&id, mob) in mobs.iter_mut() {
                    f(id, mob);
                }
            }
            Some(ids) => {
                for &id in ids {
                    if let Some(mob) = mobs.get_mut(&id) {
                        f(id, mob);
                    }
                }
            }
        }
    }

    /// How many mobs are awake, all of `mobs` when every one is.
    pub fn count(&self, mobs: &HashMap<MobId, ServerMob>) -> usize {
        self.0.as_ref().map_or(mobs.len(), Vec::len)
    }
}

/// Where the mobs are awake: the chunk columns within `MOB_SIMULATION_DISTANCE` of the chunk of
/// a player, and the areas of the twins its portals show, as far at most.
struct AwakeArea {
    columns: HashSet<IVec2>,
    twins: Vec<TwinArea>,
}

impl AwakeArea {
    /// The area of the players of `world_map`; none without a player.
    fn of(world_map: &ServerWorldMap) -> Option<Self> {
        if world_map.players.is_empty() {
            return None;
        }
        let radius = MOB_SIMULATION_DISTANCE;
        let mut area = Self {
            columns: HashSet::new(),
            twins: Vec::new(),
        };
        for player in world_map.players.values() {
            let reach = ChunkReach::of_player(
                player,
                world_map.render_distances.get(player.id),
                world_map.chunks.portals(),
            );
            let center = reach.center.xz();
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    if dx * dx + dz * dz <= radius * radius {
                        area.columns.insert(center + IVec2::new(dx, dz));
                    }
                }
            }
            area.twins
                .extend(reach.areas().into_iter().map(|twin| TwinArea {
                    radius: twin.radius.min(radius),
                    ..twin
                }));
        }
        Some(area)
    }

    fn holds(&self, position: Vec3) -> bool {
        let chunk = world_position_to_chunk_position(position);
        self.columns.contains(&chunk.xz()) || self.twins.iter().any(|twin| twin.contains(chunk, 0))
    }
}

/// Works out which mobs are awake in this tick (`AwakeMobs`), and ages the sleeping animals
/// once in `SLEEP_TICK_INTERVAL` ticks.
pub fn wake_system(mut world_map: ResMut<ServerWorldMap>, time: Res<ServerTime>) {
    wake(
        world_map.as_mut(),
        time.0.is_multiple_of(SLEEP_TICK_INTERVAL),
    );
}

/// `wake_system`, aging the sleepers when `slow_tick`.
fn wake(world_map: &mut ServerWorldMap, slow_tick: bool) {
    let Some(area) = AwakeArea::of(world_map) else {
        world_map.awake_mobs = AwakeMobs::default();
        return;
    };
    let ServerWorldMap {
        mobs,
        chunks,
        changed_mobs,
        awake_mobs,
        ..
    } = world_map;
    let mut awake = Vec::new();
    for (&id, mob) in mobs.iter_mut() {
        if mob.kind.is_projectile()
            || mob.kind.is_boss()
            || mob.position.is_finite() && area.holds(mob.position)
        {
            awake.push(id);
        } else if slow_tick && mob.kind.is_animal() && is_terrain_loaded(mob.position, chunks) {
            super::breeding::age(
                id,
                mob,
                SLEEP_TICK_INTERVAL as u32,
                changed_mobs,
                |mob, at| !super::behavior::collides_at(mob, chunks, at),
            );
        }
    }
    *awake_mobs = AwakeMobs(Some(awake));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::math::IVec3;
    use bevy::time::{Fixed, Time};
    use shared::players::Player;
    use shared::world::{
        ChunkMap, FaceDirection, MobKind, Portal, PortalColor, GROW_TICKS, PORTAL_VIEW_RADIUS,
    };
    use shared::{CHUNK_SIZE, TICKS_PER_SECOND};
    use std::time::Duration;

    /// The x of the middle of the chunk `chunks` chunks along x from the origin.
    fn x_of(chunks: i32) -> f32 {
        (chunks * CHUNK_SIZE) as f32 + CHUNK_SIZE as f32 / 2.0
    }

    /// A sheep in the air of the chunk `chunks` along x: awake, it falls.
    fn sheep(chunks: i32) -> ServerMob {
        ServerMob::new(MobKind::Sheep, Vec3::new(x_of(chunks), 24.0, 8.0))
    }

    /// A world with the chunks along x from -1 to `last` loaded, at z 0, and a player for each
    /// of `players`, in the middle of the chunk that far along x, of render distance 8.
    fn world(last: i32, players: &[i32], mobs: Vec<ServerMob>) -> ServerWorldMap {
        let mut map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(
                IVec3::new(-CHUNK_SIZE, 0, 0),
                IVec3::new(
                    (last + 1) * CHUNK_SIZE - 1,
                    2 * CHUNK_SIZE - 1,
                    CHUNK_SIZE - 1,
                ),
            ),
            ..Default::default()
        };
        for (i, &chunks) in players.iter().enumerate() {
            let feet = Vec3::new(x_of(chunks), 20.0, 8.0);
            let id = i as u64 + 1;
            let player = Player::new(
                id,
                format!("P{id}"),
                feet,
                Transform::from_translation(feet),
            );
            map.render_distances.set(id, 8, 64);
            map.players.insert(id, player);
        }
        map.mobs = mobs
            .into_iter()
            .enumerate()
            .map(|(i, mob)| (i as u128, mob))
            .collect();
        map
    }

    /// Which of the mobs of `map` moved in one tick: `wake`, then the step of the mobs.
    fn moved(map: ServerWorldMap) -> Vec<MobId> {
        let before: HashMap<MobId, Vec3> = map
            .mobs
            .iter()
            .map(|(&id, mob)| (id, mob.position))
            .collect();
        let mut map = map;
        wake(&mut map, false);
        let mut world = World::new();
        world.insert_resource(map);
        let mut time = Time::<Fixed>::default();
        time.advance_by(Duration::from_secs_f64(1.0 / TICKS_PER_SECOND as f64));
        world.insert_resource(time);
        world
            .run_system_once(super::super::behavior::mob_behavior_system)
            .unwrap();
        let map = world.resource::<ServerWorldMap>();
        let mut moved: Vec<MobId> = map
            .mobs
            .iter()
            .filter(|(id, mob)| mob.position != before[id])
            .map(|(&id, _)| id)
            .collect();
        moved.sort();
        // A sleeping mob is not marked changed: its clients are sent nothing
        for id in before.keys() {
            assert_eq!(map.changed_mobs.contains(id), moved.contains(id), "{id}");
        }
        moved
    }

    #[test]
    fn a_mob_farther_than_the_simulation_distance_from_every_player_sleeps() {
        assert_eq!(MOB_SIMULATION_DISTANCE, 8);
        // 7 and 8 chunks away live, 9 sleeps
        let map = world(10, &[0], vec![sheep(7), sheep(8), sheep(9)]);
        assert_eq!(moved(map), [0, 1]);
    }

    #[test]
    fn a_mob_far_from_one_player_but_near_another_lives() {
        let map = world(10, &[0, 10], vec![sheep(9)]);
        assert_eq!(moved(map), [0]);
    }

    #[test]
    fn every_mob_lives_in_a_world_with_no_player() {
        let map = world(10, &[], vec![sheep(9), sheep(0)]);
        assert_eq!(moved(map), [0, 1]);
    }

    #[test]
    fn a_mob_by_the_twin_of_a_portal_a_player_sees_lives() {
        let twin = 40;
        let mut map = world(
            twin + PORTAL_VIEW_RADIUS + 2,
            &[0],
            vec![sheep(twin + 1), sheep(twin + PORTAL_VIEW_RADIUS + 2)],
        );
        for (color, chunk) in [(PortalColor::Blue, 3), (PortalColor::Orange, twin)] {
            map.chunks.portals_mut().insert(Portal {
                owner: 1,
                color,
                anchor: IVec3::new(chunk * CHUNK_SIZE + 4, 4, 4),
                face: FaceDirection::PlusZ,
                up: FaceDirection::PlusY,
            });
        }
        assert_eq!(moved(map), [0]);
    }

    #[test]
    fn a_sleeping_young_animal_grows_up_slowly_once_in_a_while() {
        let young = ServerMob::young(MobKind::Sheep, Vec3::new(x_of(9), 24.0, 8.0));
        let mut map = world(10, &[0], vec![young]);
        assert_eq!(map.mobs[&0].growing, GROW_TICKS);
        wake(&mut map, false);
        assert_eq!(map.mobs[&0].growing, GROW_TICKS);
        wake(&mut map, true);
        assert_eq!(
            map.mobs[&0].growing,
            GROW_TICKS - SLEEP_TICK_INTERVAL as u32
        );
        // As fast as an awake one, over the ticks: it grows up in the end
        for _ in 0..GROW_TICKS / SLEEP_TICK_INTERVAL as u32 {
            wake(&mut map, true);
        }
        assert!(!map.mobs[&0].is_young());
        assert!(map.changed_mobs.contains(&0));
    }
}
