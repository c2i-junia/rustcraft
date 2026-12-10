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
//! awake, their own systems flying and fighting them. A giant is awake while a player sees it,
//! as far as it is sent (`giants::view_distance`), and sleeps only once none does.

use bevy::platform::collections::{HashMap, HashSet};

use bevy::math::{IVec2, Vec2, Vec3};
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
pub struct AwakeMobs {
    ids: Option<Vec<MobId>>,
    /// The centres of the area (`AwakeArea::key`) the ids were listed for.
    key: Option<AreaKey>,
    /// The mobs changed since the ids were listed (`note_changed`): new ones, or moved, which
    /// may have come into the area.
    touched: Vec<MobId>,
    /// Those of `touched` when the ids were listed: the mobs changed between the last two
    /// broadcasts, which a system may have to look at even asleep (`ids_with_changed`).
    noted: Vec<MobId>,
}

impl AwakeMobs {
    /// Notes the mobs `changed` since the last broadcast, which drains them: the next
    /// `wake_system` looks at them as well as at the mobs awake.
    pub fn note_changed(&mut self, changed: &HashSet<MobId>) {
        if self.ids.is_some() {
            self.touched.extend(changed);
        }
    }

    /// The mobs of `mobs` that are awake, with their ids.
    pub fn iter<'a>(
        &'a self,
        mobs: &'a HashMap<MobId, ServerMob>,
    ) -> Box<dyn Iterator<Item = (MobId, &'a ServerMob)> + 'a> {
        match &self.ids {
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
        match &self.ids {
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

    /// The ids of the mobs of `mobs` that are awake or changed since the broadcast before the
    /// last (`changed` since the last one, and `noted`), those `keep` holds, each once, in the
    /// order of their ids: every mob a change could have concerned since the last tick. The
    /// projectiles, always awake, with those shot in this tick after `wake_system`
    /// (`mob::add_mob` marks them changed); the mobs a lead was put on, or a rider got on, even
    /// if they fell asleep since. Their systems need not look at every mob of the world.
    pub fn ids_with_changed(
        &self,
        mobs: &HashMap<MobId, ServerMob>,
        changed: &HashSet<MobId>,
        keep: impl Fn(&ServerMob) -> bool,
    ) -> Vec<MobId> {
        let mut ids: Vec<MobId> = match &self.ids {
            None => mobs
                .iter()
                .filter(|(_, mob)| keep(mob))
                .map(|(&id, _)| id)
                .collect(),
            Some(ids) => ids
                .iter()
                .chain(&self.noted)
                .chain(changed)
                .copied()
                .filter(|id| mobs.get(id).is_some_and(&keep))
                .collect(),
        };
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Only the mobs of `ids` awake, and none changed: as if they were all the players came near.
    #[cfg(test)]
    pub fn only(ids: Vec<MobId>) -> Self {
        Self {
            ids: Some(ids),
            ..Default::default()
        }
    }

    /// How many mobs are awake, all of `mobs` when every one is.
    pub fn count(&self, mobs: &HashMap<MobId, ServerMob>) -> usize {
        self.ids.as_ref().map_or(mobs.len(), Vec::len)
    }
}

/// What an `AwakeArea` is made from: the chunk columns of the players, sorted, and the twin
/// areas.
type AreaKey = (Vec<IVec2>, Vec<TwinArea>);

/// Where the mobs are awake: the chunk columns within `MOB_SIMULATION_DISTANCE` of the chunk of
/// a player, and the areas of the twins its portals show, as far at most.
struct AwakeArea {
    centres: Vec<IVec2>,
    columns: HashSet<IVec2>,
    /// The corners of the box around the columns: most mobs are outside, and told so without
    /// hashing.
    low: IVec2,
    high: IVec2,
    twins: Vec<TwinArea>,
    /// Where each player stands along x and z, and its render distance in chunks: the giants
    /// within its view of them are awake (`super::giants::view_distance`).
    viewers: Vec<(Vec2, i32)>,
}

impl AwakeArea {
    /// The area of the players of `world_map`; none without a player.
    fn of(world_map: &ServerWorldMap) -> Option<Self> {
        if world_map.players.is_empty() {
            return None;
        }
        let radius = MOB_SIMULATION_DISTANCE;
        let mut area = Self {
            centres: Vec::new(),
            columns: HashSet::new(),
            low: IVec2::MAX,
            high: IVec2::MIN,
            twins: Vec::new(),
            viewers: Vec::new(),
        };
        for player in world_map.players.values() {
            let render_distance = world_map.render_distances.get(player.id);
            if player.position.is_finite() {
                area.viewers.push((player.position.xz(), render_distance));
            }
            let reach = ChunkReach::of_player(player, render_distance, world_map.chunks.portals());
            let center = reach.center.xz();
            area.centres.push(center);
            area.low = area.low.min(center - radius);
            area.high = area.high.max(center + radius);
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

    fn key(&self) -> AreaKey {
        let mut centres = self.centres.clone();
        centres.sort_by_key(|centre| (centre.x, centre.y));
        (centres, self.twins.clone())
    }

    /// Whether `mob` is awake in the area: the projectiles and the boss always are, a giant
    /// while a player sees it.
    fn wakes(&self, mob: &ServerMob) -> bool {
        if let Some(giant) = mob.giant.as_ref().filter(|_| mob.kind.is_giant()) {
            return mob.position.is_finite()
                && self.viewers.iter().any(|&(at, render_distance)| {
                    let reach = super::giants::view_distance(render_distance, giant.size);
                    at.distance_squared(mob.position.xz()) <= reach * reach
                });
        }
        mob.kind.is_projectile()
            || mob.kind.is_boss()
            || mob.position.is_finite() && self.holds(mob.position)
    }

    fn holds(&self, position: Vec3) -> bool {
        let chunk = world_position_to_chunk_position(position);
        let column = chunk.xz();
        column.cmpge(self.low).all()
            && column.cmple(self.high).all()
            && self.columns.contains(&column)
            || self.twins.iter().any(|twin| twin.contains(chunk, 0))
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

/// `wake_system`, aging the sleepers when `slow_tick`. Every mob is looked at on a slow tick,
/// and once the players moved to other chunks or the twins they see changed; in between, only
/// those awake and those changed since (`AwakeMobs::note_changed`): a sleeping mob does not
/// move. One moved without being marked changed would wake on the next slow tick.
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
    let key = area.key();
    let touched = std::mem::take(&mut awake_mobs.touched);
    let mut awake = Vec::new();
    match awake_mobs.ids.take() {
        Some(previous) if !slow_tick && awake_mobs.key.as_ref() == Some(&key) => {
            let mut seen = HashSet::new();
            for id in previous
                .into_iter()
                .chain(touched.iter().copied())
                .chain(changed_mobs.iter().copied())
            {
                if seen.insert(id) && mobs.get(&id).is_some_and(|mob| area.wakes(mob)) {
                    awake.push(id);
                }
            }
        }
        _ => {
            for (&id, mob) in mobs.iter_mut() {
                if area.wakes(mob) {
                    awake.push(id);
                } else if slow_tick
                    && mob.kind.is_animal()
                    && is_terrain_loaded(mob.position, chunks)
                {
                    super::breeding::age(
                        id,
                        mob,
                        SLEEP_TICK_INTERVAL as u32,
                        changed_mobs,
                        |mob, at| !super::behavior::collides_at(mob, chunks, at),
                    );
                }
            }
        }
    }
    *awake_mobs = AwakeMobs {
        ids: Some(awake),
        key: Some(key),
        touched: Vec::new(),
        noted: touched,
    };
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
            .filter(|&(id, mob)| mob.position != before[id])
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
    fn a_giant_far_beyond_the_simulation_distance_is_awake_while_a_player_sees_it() {
        let size = 64.0;
        let giant = |chunks: i32| {
            ServerMob::new_giant(MobKind::Titan, Vec3::new(x_of(chunks), 20.0, 8.0), size)
        };
        // the player sees 8 chunks and a giant's size farther: 12 chunks of 16 blocks
        let seen = MOB_SIMULATION_DISTANCE + 3;
        let unseen = MOB_SIMULATION_DISTANCE + 6;
        let mut map = world(unseen, &[0], vec![giant(seen), giant(unseen), sheep(seen)]);
        wake(&mut map, false);
        let mut awake: Vec<MobId> = map.awake_mobs.iter(&map.mobs).map(|(id, _)| id).collect();
        awake.sort();
        assert_eq!(awake, [0]);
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
    fn a_mob_that_comes_near_a_player_between_two_slow_ticks_wakes_at_once() {
        let mut map = world(10, &[0], vec![sheep(9)]);
        wake(&mut map, true);
        assert_eq!(map.awake_mobs.count(&map.mobs), 0);
        // Born near the player, then brought near it, both marked changed and broadcast
        let born = super::super::add_mob(&mut map.mobs, &mut map.changed_mobs, sheep(1));
        map.mobs.get_mut(&0).unwrap().position.x = x_of(2);
        map.changed_mobs.insert(0);
        let changed = std::mem::take(&mut map.changed_mobs);
        map.awake_mobs.note_changed(&changed);
        wake(&mut map, false);
        let mut awake: Vec<MobId> = map.awake_mobs.iter(&map.mobs).map(|(id, _)| id).collect();
        awake.sort();
        assert_eq!(awake, [0, born]);
        // Gone far again, it sleeps
        map.mobs.get_mut(&born).unwrap().position.x = x_of(9);
        wake(&mut map, false);
        let awake: Vec<MobId> = map.awake_mobs.iter(&map.mobs).map(|(id, _)| id).collect();
        assert_eq!(awake, [0]);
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
