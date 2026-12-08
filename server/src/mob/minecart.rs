//! The minecarts on their rails (`shared::world::rails`): each tick, once the inputs of the
//! players are in, every minecart in loaded terrain rolls along its rails, pushed by its rider
//! looking ahead with the forward key, by the players walking into it and, for a furnace
//! minecart, by the fuel it burns. Two minecarts that run into each other go on together. The
//! riders are carried with their minecarts after it (`riding::riding_system`). A minecart is a
//! mob, saved with the others, its speed included.

use bevy::prelude::*;
use shared::{
    players::movement::is_terrain_loaded,
    world::{
        rails::{self, Drive, RIDER_PUSH, RIDER_PUSH_SPEED, WALK_PUSH, WALK_PUSH_SPEED},
        MobAction, MobId, MobKind, ServerMob,
    },
};

use crate::world::data::ServerWorldMap;

/// Below this speed a minecart keeps the way it faces, in blocks/s.
const TURN_SPEED: f32 = 0.05;
/// How close two minecarts come before they run into each other, in blocks.
const BUMP_DISTANCE: f32 = 1.0;

/// Rolls every minecart in loaded terrain for a tick, then has those that ran into each other
/// go on together.
pub fn minecart_system(mut world_map: ResMut<ServerWorldMap>) {
    // a system of the world rate
    let delta = shared::WORLD_TICK_SECS;
    let ServerWorldMap {
        players,
        mobs,
        changed_mobs,
        chunks,
        ..
    } = world_map.as_mut();
    let mut ids: Vec<MobId> = mobs
        .iter()
        .filter(|(_, mob)| mob.kind.is_cart())
        .map(|(id, _)| *id)
        .collect();
    if ids.is_empty() {
        return;
    }
    ids.sort_unstable();

    let mut rolling = Vec::new();
    for id in ids {
        let Some(mob) = mobs.get_mut(&id) else {
            continue;
        };
        if !mob.position.is_finite()
            || !mob.velocity.is_finite()
            || !is_terrain_loaded(mob.position, chunks)
        {
            continue;
        }
        let mut drive = Drive::default();
        // Its rider pushes it the way it looks
        let rider = players.values().find_map(|player| {
            let riding = player.riding.filter(|riding| riding.mob == id)?;
            Some((riding, player.camera_transform.forward().as_vec3()))
        });
        if let Some((riding, look)) = rider {
            if riding.pushing {
                drive.push = look.with_y(0.0).normalize_or_zero() * RIDER_PUSH;
                drive.push_speed = RIDER_PUSH_SPEED;
            }
        } else {
            // The players walking into it push it away
            for player in players.values() {
                if player.riding.is_some() || player.is_dead() || player.is_flying {
                    continue;
                }
                let gap = mob.position - player.position;
                let reach = (mob.width + player.width) / 2.0;
                let tall = (mob.height + player.height) / 2.0;
                if gap.x.abs() < reach && gap.z.abs() < reach && gap.y.abs() < tall {
                    drive.push += gap.with_y(0.0).normalize_or_zero() * WALK_PUSH;
                    drive.push_speed = WALK_PUSH_SPEED;
                }
            }
        }
        // A furnace minecart burns its fuel
        if let Some(engine) = mob.cart.as_mut().filter(|engine| engine.fuel > 0) {
            engine.fuel -= 1;
            drive.engine = engine.way;
            if engine.fuel == 0 {
                changed_mobs.insert(id);
            }
        }
        if roll(mob, drive, chunks, delta) {
            changed_mobs.insert(id);
        }
        rolling.push(id);
    }
    bump(&rolling, mobs, changed_mobs);
}

/// Rolls `mob` for a tick: it goes where its rails take it, facing its way along them. Returns
/// whether it moved or turned.
fn roll(mob: &mut ServerMob, drive: Drive, chunks: &shared::world::ChunkMap, delta: f32) -> bool {
    let half = mob.kind.size() / 2.0;
    let foot = mob.position - Vec3::Y * half.y;
    let rolled = rails::roll(chunks, foot, half, mob.velocity, drive, delta);
    let before = (mob.position, mob.rotation);
    mob.position = rolled.foot + Vec3::Y * half.y;
    mob.velocity = rolled.velocity;
    mob.on_ground = rolled.on_ground;
    mob.action = MobAction::Idle;
    let moving = rolled.velocity.length() > TURN_SPEED;
    if let Some(along) = rolled.along {
        let ahead = mob.rotation * Vec3::Z;
        if moving {
            mob.rotation = facing(along);
        } else if ahead.with_y(0.0).dot(along.with_y(0.0)).abs() < 0.9 {
            // put down across its rail: it turns along it
            mob.rotation = facing(along.with_y(0.0));
        }
    } else if moving && rolled.velocity.with_y(0.0).length() > TURN_SPEED {
        mob.rotation = facing(rolled.velocity.with_y(0.0));
    }
    // The furnace keeps pushing the way it goes, round the curves
    if let (Some(engine), Some(along)) = (mob.cart.as_mut(), rolled.along) {
        if engine.fuel > 0 && moving {
            engine.way = along.with_y(0.0).normalize_or_zero();
        }
    }
    before != (mob.position, mob.rotation)
}

/// The rotation of a minecart going along `way`, tilted up or down a slope.
fn facing(way: Vec3) -> Quat {
    let way = way.normalize_or_zero();
    let yaw = way.x.atan2(way.z);
    let pitch = -way.y.clamp(-1.0, 1.0).asin();
    Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch)
}

/// Two minecarts closer than `BUMP_DISTANCE` that come at each other go on at the mean of their
/// speeds, and are set apart: the one behind pushes the one ahead, a train goes together.
fn bump(
    ids: &[MobId],
    mobs: &mut bevy::platform::collections::HashMap<MobId, ServerMob>,
    changed: &mut bevy::platform::collections::HashSet<MobId>,
) {
    for (i, a) in ids.iter().enumerate() {
        for b in &ids[i + 1..] {
            let (Some(first), Some(second)) = (mobs.get(a), mobs.get(b)) else {
                continue;
            };
            let gap = second.position - first.position;
            let flat = gap.with_y(0.0);
            if flat.length() >= BUMP_DISTANCE || gap.y.abs() > first.height {
                continue;
            }
            let normal = flat.normalize_or_zero();
            if normal == Vec3::ZERO {
                continue;
            }
            let closing = (first.velocity - second.velocity).dot(normal);
            let overlap = BUMP_DISTANCE - flat.length();
            let mean = (first.velocity + second.velocity) / 2.0;
            for (id, sign) in [(*a, -1.0), (*b, 1.0)] {
                let Some(mob) = mobs.get_mut(&id) else {
                    continue;
                };
                if closing > 0.0 {
                    mob.velocity = mean;
                }
                mob.position += normal * sign * overlap / 2.0;
                changed.insert(id);
            }
        }
    }
}

/// What a new minecart carries: an empty chest, or a cold furnace.
pub fn fit_out(mob: &mut ServerMob) {
    match mob.kind {
        MobKind::ChestMinecart if mob.pack.is_none() => mob.pack = Some(Box::default()),
        MobKind::FurnaceMinecart if mob.cart.is_none() => mob.cart = Some(Default::default()),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockId, ChunkMap};

    fn track() -> ChunkMap {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        world.fill_box(
            IVec3::new(-32, -8, -32),
            IVec3::new(31, -1, 31),
            BlockId::Stone,
        );
        for x in -20..20 {
            rails::place_rail(&mut world, IVec3::new(x, 0, 0), BlockId::Rail, IVec3::X);
        }
        world
    }

    fn cart(kind: MobKind, x: f32, speed: f32) -> ServerMob {
        let mut mob = ServerMob::new(kind, ServerMob::standing_at(kind, x, 0.0, 0.5));
        mob.velocity = Vec3::X * speed;
        fit_out(&mut mob);
        mob
    }

    #[test]
    fn a_furnace_minecart_pushes_itself_while_it_burns_and_a_cart_ahead_with_it() {
        let world = track();
        let mut furnace = cart(MobKind::FurnaceMinecart, -10.5, 0.0);
        furnace.cart = Some(shared::world::CartEngine {
            fuel: 40,
            way: Vec3::X,
        });
        let chest = cart(MobKind::ChestMinecart, -8.5, 0.0);
        let mut mobs = bevy::platform::collections::HashMap::from([(1, furnace), (2, chest)]);
        let mut changed = bevy::platform::collections::HashSet::new();
        for _ in 0..60 {
            for id in [1, 2] {
                let mob = mobs.get_mut(&id).unwrap();
                let mut drive = Drive::default();
                if let Some(engine) = mob.cart.as_mut().filter(|e| e.fuel > 0) {
                    engine.fuel -= 1;
                    drive.engine = engine.way;
                }
                roll(mob, drive, &world, 0.05);
            }
            bump(&[1, 2], &mut mobs, &mut changed);
        }
        assert_eq!(mobs[&1].cart.unwrap().fuel, 0);
        assert!(mobs[&2].position.x > -6.0, "{:?}", mobs[&2].position);
        assert!(mobs[&2].position.x > mobs[&1].position.x);
        // on its rail, turned along it
        assert!((mobs[&2].position.z - 0.5).abs() < 1e-3);
        assert!((mobs[&2].rotation * Vec3::Z).x.abs() > 0.99);
    }

    #[test]
    fn a_chest_minecart_is_fitted_out_with_an_empty_chest() {
        let chest = cart(MobKind::ChestMinecart, 0.5, 0.0);
        assert!(chest
            .pack
            .is_some_and(|pack| pack.stacks().next().is_none()));
        assert!(cart(MobKind::Minecart, 0.5, 0.0).pack.is_none());
    }
}
