//! Animals are born on approach. The animals of a chunk (the herds of its surface, the fish of
//! its sea, the creatures of its deep caves, the villagers and the pens of its village) are not
//! born when it is generated, which a large render distance does a kilometre away, but once a
//! player first comes within `MOB_BIRTH_DISTANCE` chunks of it, along x and z, or it lies in the
//! area of a twin a player sees through a portal, as far at most. Until then it is `Unborn`,
//! which `world.ron` keeps: they are born once only, where and as the generator puts them
//! (`WorldGenerator::chunk_animals`, from the seed and the chunk).
//!
//! `MOB_BIRTH_DISTANCE` is the distance a client forgets a mob at, `MOB_VIEW_DISTANCE` and its
//! margin: a mob is born beyond the view, out of sight, and walks into it like any other.
//!
//! A world saved before this holds the animals of every chunk it saved (its `world.ron` has no
//! unborn chunks): only the chunks generated since wait for a player.

use std::collections::HashMap;

use bevy::math::{IVec2, IVec3, Vec3Swizzles};
use shared::world::{ChunkReach, ServerMob, TwinArea};
use shared::{MOB_VIEW_DISTANCE, MOB_VIEW_MARGIN};

use crate::world::data::ServerWorldMap;
use crate::world::generation::WorldGenerator;

/// How far from a player, in chunks along x and z between the centres of their columns, the
/// animals of a chunk are born. A column whose centre is this far holds no point nearer than
/// `MOB_VIEW_DISTANCE` to the player's, the client being told of the mobs within that.
pub const MOB_BIRTH_DISTANCE: i32 = MOB_VIEW_DISTANCE + MOB_VIEW_MARGIN;

/// The chunks generated whose animals are not born yet, by column of chunks.
#[derive(Default, Debug)]
pub struct Unborn {
    columns: HashMap<IVec2, Vec<i32>>,
    /// Those added since the last `approached`, which a player may be near already.
    fresh: Vec<IVec3>,
    /// What the area of the last `approached` was made from: while it is the same, only the
    /// fresh chunks are looked at.
    key: Option<AreaKey>,
}

/// The chunk columns of the players, sorted, and the twin areas.
type AreaKey = (Vec<IVec2>, Vec<TwinArea>);

impl Unborn {
    /// The unborn chunks `chunks`, as `world.ron` lists them.
    pub fn from_saved(chunks: impl IntoIterator<Item = IVec3>) -> Self {
        let mut unborn = Self::default();
        for chunk in chunks {
            unborn.insert(chunk);
        }
        unborn
    }

    /// Notes that the animals of the chunk `chunk`, just generated, are not born yet.
    pub fn insert(&mut self, chunk: IVec3) {
        let ys = self.columns.entry(chunk.xz()).or_default();
        if !ys.contains(&chunk.y) {
            ys.push(chunk.y);
            self.fresh.push(chunk);
        }
    }

    pub fn contains(&self, chunk: IVec3) -> bool {
        self.columns
            .get(&chunk.xz())
            .is_some_and(|ys| ys.contains(&chunk.y))
    }

    pub fn len(&self) -> usize {
        self.columns.values().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }

    /// The unborn chunks, sorted, as `world.ron` lists them.
    pub fn to_saved(&self) -> Vec<IVec3> {
        let mut chunks: Vec<IVec3> = self
            .columns
            .iter()
            .flat_map(|(column, ys)| ys.iter().map(|&y| IVec3::new(column.x, y, column.y)))
            .collect();
        chunks.sort_by_key(|chunk| (chunk.x, chunk.z, chunk.y));
        chunks
    }

    /// Takes the unborn chunks within the area of `reaches`, those of the players.
    fn approached(&mut self, reaches: &[ChunkReach]) -> Vec<IVec3> {
        let area = BirthArea::of(reaches);
        let key = area.key();
        let fresh = std::mem::take(&mut self.fresh);
        if self.columns.is_empty() {
            self.key = Some(key);
            return Vec::new();
        }
        let mut approached = Vec::new();
        if self.key.as_ref() == Some(&key) {
            approached.extend(fresh.into_iter().filter(|&chunk| area.holds(chunk)));
        } else {
            for column in area.columns() {
                if let Some(ys) = self.columns.get(&column) {
                    approached.extend(
                        ys.iter()
                            .map(|&y| IVec3::new(column.x, y, column.y))
                            .filter(|&chunk| area.holds(chunk)),
                    );
                }
            }
            self.key = Some(key);
        }
        approached.sort_by_key(|chunk| (chunk.x, chunk.y, chunk.z));
        approached.dedup();
        for chunk in &approached {
            self.remove(*chunk);
        }
        approached
    }

    fn remove(&mut self, chunk: IVec3) {
        if let Some(ys) = self.columns.get_mut(&chunk.xz()) {
            ys.retain(|&y| y != chunk.y);
            if ys.is_empty() {
                self.columns.remove(&chunk.xz());
            }
        }
    }
}

/// Where the animals are born: the chunk columns within `MOB_BIRTH_DISTANCE` of the column of
/// a player, and the areas of the twins its portals show, as far at most.
struct BirthArea {
    centres: Vec<IVec2>,
    twins: Vec<TwinArea>,
}

impl BirthArea {
    fn of(reaches: &[ChunkReach]) -> Self {
        let mut centres: Vec<IVec2> = reaches.iter().map(|reach| reach.center.xz()).collect();
        centres.sort_by_key(|centre| (centre.x, centre.y));
        centres.dedup();
        let mut twins: Vec<TwinArea> = reaches
            .iter()
            .flat_map(ChunkReach::areas)
            .map(|twin| TwinArea {
                radius: twin.radius.min(MOB_BIRTH_DISTANCE),
                ..twin
            })
            .collect();
        twins.dedup();
        Self { centres, twins }
    }

    fn key(&self) -> AreaKey {
        (self.centres.clone(), self.twins.clone())
    }

    /// The columns of the area, some more than once.
    fn columns(&self) -> impl Iterator<Item = IVec2> + '_ {
        let around = |centre: IVec2, radius: i32| {
            (-radius..=radius)
                .flat_map(move |dx| (-radius..=radius).map(move |dz| centre + IVec2::new(dx, dz)))
        };
        self.centres
            .iter()
            .flat_map(move |&centre| around(centre, MOB_BIRTH_DISTANCE))
            .chain(
                self.twins
                    .iter()
                    .flat_map(move |twin| around(twin.twin.xz(), twin.radius)),
            )
    }

    fn holds(&self, chunk: IVec3) -> bool {
        let column = chunk.xz();
        self.centres.iter().any(|&centre| {
            (column - centre).length_squared() <= MOB_BIRTH_DISTANCE * MOB_BIRTH_DISTANCE
        }) || self.twins.iter().any(|twin| twin.contains(chunk, 0))
    }
}

/// Bears the animals of the unborn chunks of `world_map` that its players came near, as
/// `generator` puts them, and gives them to `born`.
pub fn bear(world_map: &mut ServerWorldMap, generator: &WorldGenerator, born: &mut Vec<ServerMob>) {
    if world_map.unborn.is_empty() && world_map.unborn.fresh.is_empty() {
        return;
    }
    let portals = world_map.chunks.portals();
    let reaches: Vec<ChunkReach> = world_map
        .players
        .values()
        .map(|player| {
            ChunkReach::of_player(player, world_map.render_distances.get(player.id), portals)
        })
        .collect();
    for chunk in world_map.unborn.approached(&reaches) {
        born.extend(generator.chunk_animals(chunk));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::Player;
    use shared::CHUNK_SIZE;

    fn reach_at(chunk: IVec3) -> ChunkReach {
        let player = Player {
            position: (chunk * CHUNK_SIZE).as_vec3() + bevy::math::Vec3::splat(8.0),
            ..Default::default()
        };
        ChunkReach::of_player(&player, 64, &Default::default())
    }

    #[test]
    fn a_chunk_is_born_once_a_player_comes_within_the_birth_distance_and_once_only() {
        let far = IVec3::new(MOB_BIRTH_DISTANCE + 1, 3, 0);
        let mut unborn = Unborn::from_saved([far]);
        let origin = [reach_at(IVec3::ZERO)];
        assert!(unborn.approached(&origin).is_empty());
        assert!(unborn.contains(far));
        let nearer = [reach_at(IVec3::new(1, 0, 0))];
        assert_eq!(unborn.approached(&nearer), vec![far]);
        assert!(unborn.is_empty());
        assert!(unborn.approached(&[reach_at(far)]).is_empty());
    }

    #[test]
    fn the_birth_area_is_round_and_holds_every_column_the_mob_view_can_reach() {
        let mut unborn = Unborn::default();
        let diagonal = IVec3::new(10, 0, 10);
        let edge = IVec3::new(0, -4, MOB_BIRTH_DISTANCE);
        unborn.insert(diagonal);
        unborn.insert(edge);
        assert_eq!(unborn.approached(&[reach_at(IVec3::ZERO)]), vec![edge]);
        assert!(unborn.contains(diagonal));
        // every column a point of which is within the mob view is born
        let view = (MOB_VIEW_DISTANCE * CHUNK_SIZE) as f32;
        for dx in -MOB_BIRTH_DISTANCE - 2..=MOB_BIRTH_DISTANCE + 2 {
            for dz in -MOB_BIRTH_DISTANCE - 2..=MOB_BIRTH_DISTANCE + 2 {
                let nearest = bevy::math::Vec2::new(
                    (dx.abs() * CHUNK_SIZE - CHUNK_SIZE / 2).max(0) as f32,
                    (dz.abs() * CHUNK_SIZE - CHUNK_SIZE / 2).max(0) as f32,
                );
                if nearest.length() < view {
                    assert!(
                        BirthArea::of(&[reach_at(IVec3::ZERO)]).holds(IVec3::new(dx, 0, dz)),
                        "{dx} {dz}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_chunk_generated_near_a_player_who_stays_is_born_at_once() {
        let mut unborn = Unborn::default();
        let here = [reach_at(IVec3::ZERO)];
        assert!(unborn.approached(&here).is_empty());
        unborn.insert(IVec3::new(2, 1, 2));
        unborn.insert(IVec3::new(40, 1, 2));
        assert_eq!(unborn.approached(&here), vec![IVec3::new(2, 1, 2)]);
        assert_eq!(unborn.to_saved(), vec![IVec3::new(40, 1, 2)]);
    }

    #[test]
    fn no_chunk_is_born_without_a_player() {
        let mut unborn = Unborn::from_saved([IVec3::ZERO]);
        assert!(unborn.approached(&[]).is_empty());
        assert_eq!(unborn.len(), 1);
    }
}
