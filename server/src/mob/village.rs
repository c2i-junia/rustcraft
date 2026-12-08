//! The villages grow: two villagers near each other, by day, have a child when a bed of their
//! village is free, at most once in `BREED_DAYS`. The child is born grown, by the free bed,
//! whose side becomes its home; it takes the profession of a workstation of the village that
//! lacks a villager, else that of one of its parents. A village thus grows with the beds and the
//! workstations its players build.

use bevy::platform::collections::HashMap;

use bevy::prelude::*;
use rand::Rng;
use shared::world::trade::{market_day, profession_at};
use shared::world::{
    decor::BED_HEAD, hostiles::is_night, ChunkMap, MobId, MobKind, ServerMob, Villager,
};

use super::villager::can_stand;
use crate::init::ServerTime;
use crate::world::data::ServerWorldMap;

/// Ticks between two looks at the villages.
const GROWTH_INTERVAL: u64 = 600;
/// Days between two children of a villager.
pub const BREED_DAYS: u64 = 2;
/// Two villagers closer than this to each other, in blocks, may have a child.
const MATE_DISTANCE: f32 = 8.0;
/// How far from the home of a villager its village reaches for the beds and the workstations,
/// in blocks along x and z, and above and below.
const VILLAGE_REACH: i32 = 24;
const VILLAGE_HEIGHT: i32 = 8;
/// A bed with the home of a villager this close to it, along each axis, is taken.
const BED_TAKEN: i32 = 2;

/// Looks at the villages every `GROWTH_INTERVAL` ticks: a child is born where it may.
pub fn village_growth_system(mut world_map: ResMut<ServerWorldMap>, time: Res<ServerTime>) {
    if !time.0.is_multiple_of(GROWTH_INTERVAL) || is_night(world_map.day_tick(time.0)) {
        return;
    }
    let day = market_day(time.0);
    let ServerWorldMap {
        chunks,
        mobs,
        changed_mobs,
        ..
    } = world_map.as_mut();
    if let Some(child) = birth(chunks, mobs, day, &mut rand::thread_rng()) {
        super::add_mob(mobs, changed_mobs, child);
    }
}

/// Whether `villager` may have a child on `day`.
fn may_breed(villager: &Villager, day: u64) -> bool {
    villager.bred == 0 || day + 1 >= villager.bred + BREED_DAYS
}

/// The first child two villagers of `mobs` may have on `day`, their parents marked; none when no
/// two may.
pub fn birth(
    chunks: &ChunkMap,
    mobs: &mut HashMap<MobId, ServerMob>,
    day: u64,
    rng: &mut impl Rng,
) -> Option<ServerMob> {
    let villagers: Vec<(MobId, MobKind, IVec3, Vec3)> = mobs
        .iter()
        .filter_map(|(&id, mob)| {
            let villager = mob.villager.as_ref()?;
            let home = villager.home?;
            may_breed(villager, day).then_some((id, mob.kind, home, mob.position))
        })
        .collect();
    let homes: Vec<(MobKind, IVec3)> = mobs
        .values()
        .filter_map(|mob| Some((mob.kind, mob.villager.as_ref()?.home?)))
        .collect();
    for (i, &(a, kind_a, home, at)) in villagers.iter().enumerate() {
        let Some(&(b, kind_b, ..)) = villagers[i + 1..]
            .iter()
            .find(|(_, _, _, there)| there.distance(at) <= MATE_DISTANCE)
        else {
            continue;
        };
        let Some((bed, stations)) = free_bed(chunks, home, &homes) else {
            continue;
        };
        let Some(cell) = beside(chunks, bed) else {
            continue;
        };
        let kind = profession(&stations, &homes, home).unwrap_or(if rng.gen_bool(0.5) {
            kind_a
        } else {
            kind_b
        });
        for parent in [a, b] {
            if let Some(villager) = mobs.get_mut(&parent).and_then(|m| m.villager.as_mut()) {
                villager.bred = day + 1;
            }
        }
        let feet = cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        let mut villager = Villager::living_at(cell);
        villager.bred = day + 1;
        return Some(ServerMob {
            villager: Some(villager),
            action_ticks: 1,
            ..ServerMob::new(kind, ServerMob::standing_at(kind, feet.x, feet.y, feet.z))
        });
    }
    None
}

/// The free bed nearest to `home`, and the workstations about it with their places: none when
/// every bed of the village has a villager living by it, or a chunk of it is not loaded.
fn free_bed(
    chunks: &ChunkMap,
    home: IVec3,
    homes: &[(MobKind, IVec3)],
) -> Option<(IVec3, Vec<(MobKind, IVec3)>)> {
    let mut beds = Vec::new();
    let mut stations = Vec::new();
    for dx in -VILLAGE_REACH..=VILLAGE_REACH {
        for dz in -VILLAGE_REACH..=VILLAGE_REACH {
            for dy in -VILLAGE_HEIGHT..=VILLAGE_HEIGHT {
                let at = home + IVec3::new(dx, dy, dz);
                let Some(block) = chunks.get_block(at) else {
                    continue;
                };
                // a bed of two blocks is one bed, at its foot
                if block.id.is_bedroll() && block.level & BED_HEAD == 0 {
                    beds.push(at);
                } else if let Some(kind) = profession_at(block.id) {
                    stations.push((kind, at));
                }
            }
        }
    }
    let taken = |bed: IVec3| {
        homes.iter().any(|&(_, home)| {
            let gap = (home - bed).abs();
            gap.x <= BED_TAKEN && gap.z <= BED_TAKEN && gap.y <= 1
        })
    };
    let bed = beds
        .into_iter()
        .filter(|&bed| !taken(bed))
        .min_by_key(|bed| (*bed - home).abs().element_sum())?;
    Some((bed, stations))
}

/// A cell beside `bed` a villager stands in.
fn beside(chunks: &ChunkMap, bed: IVec3) -> Option<IVec3> {
    [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
        .into_iter()
        .map(|side| bed + side)
        .find(|&cell| can_stand(chunks, cell))
}

/// The profession of a workstation of `stations` that has fewer villagers of its profession
/// about `home` than workstations: the one nearest to `home`.
fn profession(
    stations: &[(MobKind, IVec3)],
    homes: &[(MobKind, IVec3)],
    home: IVec3,
) -> Option<MobKind> {
    let near = |at: IVec3| {
        let gap = (at - home).abs();
        gap.x <= VILLAGE_REACH && gap.z <= VILLAGE_REACH && gap.y <= VILLAGE_HEIGHT
    };
    let mut lacking: Vec<&(MobKind, IVec3)> = stations
        .iter()
        .filter(|(kind, _)| {
            let workstations = stations.iter().filter(|(k, _)| k == kind).count();
            let working = homes
                .iter()
                .filter(|(k, at)| k == kind && near(*at))
                .count();
            working < workstations
        })
        .collect();
    lacking.sort_by_key(|(_, at)| (*at - home).abs().element_sum());
    lacking.first().map(|(kind, _)| *kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};
    use shared::world::trade::workstation;
    use shared::world::{BlockData, BlockDirection, BlockId};

    fn set(chunks: &mut ChunkMap, at: IVec3, id: BlockId) {
        chunks.set_block(at, BlockData::new(id, BlockDirection::Front));
    }

    fn villager(kind: MobKind, home: IVec3) -> ServerMob {
        let feet = home.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        ServerMob {
            villager: Some(Villager::living_at(home)),
            ..ServerMob::new(kind, ServerMob::standing_at(kind, feet.x, feet.y, feet.z))
        }
    }

    #[test]
    fn two_villagers_have_a_child_by_a_free_bed_who_works_at_the_free_workstation() {
        let mut chunks = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        chunks.fill_box(
            IVec3::new(-30, 0, -30),
            IVec3::new(30, 0, 30),
            BlockId::Dirt,
        );
        let mut rng = StdRng::seed_from_u64(1);
        let mut mobs = HashMap::from([
            (1, villager(MobKind::Farmer, IVec3::new(0, 1, 0))),
            (2, villager(MobKind::Smith, IVec3::new(3, 1, 0))),
        ]);
        // Their beds, by their homes: no bed is free
        set(&mut chunks, IVec3::new(1, 1, 1), BlockId::Bedroll);
        set(&mut chunks, IVec3::new(4, 1, 1), BlockId::Bedroll);
        assert!(birth(&chunks, &mut mobs, 5, &mut rng).is_none());
        // A free bed, and a free loom
        let bed = IVec3::new(10, 1, 6);
        set(&mut chunks, bed, BlockId::Bedroll);
        let loom = workstation(MobKind::Shepherd).unwrap();
        set(&mut chunks, IVec3::new(12, 1, 6), loom);
        let child = birth(&chunks, &mut mobs, 5, &mut rng).expect("a child");
        assert_eq!(child.kind, MobKind::Shepherd);
        let home = child.villager.as_ref().unwrap().home.unwrap();
        assert_eq!((home - bed).abs().element_sum(), 1);
        // The parents wait for their next child
        assert!(birth(&chunks, &mut mobs, 5, &mut rng).is_none());
        assert!(birth(&chunks, &mut mobs, 6, &mut rng).is_none());
        // The bed is the child's once it lives there
        mobs.insert(3, child);
        for mob in mobs.values_mut() {
            mob.villager.as_mut().unwrap().bred = 0;
        }
        assert!(birth(&chunks, &mut mobs, 9, &mut rng).is_none());
        // Another bed, and the loom has its shepherd: the child takes a parent's profession
        set(&mut chunks, IVec3::new(-8, 1, -8), BlockId::Bedroll);
        let child = birth(&chunks, &mut mobs, 9, &mut rng).expect("a second child");
        assert!(child.kind.is_villager() && child.kind != MobKind::Shepherd);
        // Saved with the mobs
        let parent = mobs[&1].villager.as_ref().unwrap();
        let saved: Villager = ron::from_str(&ron::to_string(parent).unwrap()).unwrap();
        assert_eq!(saved.bred, 10);
    }
}
