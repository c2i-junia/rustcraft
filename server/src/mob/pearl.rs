//! The rift pearls in flight (`shared::world::pearl`), once per fixed step after the arrows: a
//! pearl is a mob of its own kind (`MobKind::ThrownPearl`, a projectile), which every client
//! sees fly. Where it lands, its thrower comes, still, for a little damage; a pearl whose thrower
//! died or left first, that falls out of the world or flies too long, is lost.

use bevy::{
    math::{bounding::Aabb3d, Vec3},
    prelude::{DetectChangesMut, Fixed, Res, ResMut, Time},
};
use shared::{
    messages::PlayerId,
    players::{game_mode::DamageSource, movement::is_terrain_loaded, Player},
    world::{
        hostiles::is_prey,
        pearl::{
            fly, landing_spot, PearlFlight, PearlHit, PearlStep, PearlThrow, PEARL_GRAVITY,
            PEARL_HALF, PEARL_LIFE_TICKS, THROWER_SAFE_TICKS,
        },
        MobAction, MobKind, ServerMob, WorldRules,
    },
};

use super::arrow::pull_on;
use crate::init::RealtimeTick;
use crate::world::{data::ServerWorldMap, rules::rules_of};
use shared::messages::mob::MobEnd;

/// A pearl `thrower` threw from `eyes`, its eyes, as `thrown`.
pub fn pearl(thrower: PlayerId, eyes: Vec3, thrown: PearlThrow) -> ServerMob {
    ServerMob {
        velocity: thrown.velocity(),
        action: MobAction::Walk,
        pearl: Some(PearlFlight { thrower, ticks: 0 }),
        ..ServerMob::new(MobKind::ThrownPearl, eyes - Vec3::Y * 0.1)
    }
}

/// One step of every pearl in flight: those that landed, were lost, or whose thrower is gone,
/// are removed, and the clients are told by the next broadcast, which no longer finds them.
pub fn pearl_system(
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<Time<Fixed>>,
    (rules, tick): (Option<Res<WorldRules>>, Option<Res<RealtimeTick>>),
) {
    let damage = rules_of(rules.as_deref()).rift_pearl_damage;
    let tick = tick.map_or(0, |tick| tick.0);
    let map = world_map.bypass_change_detection();
    // Always awake, those thrown in this tick changed
    let ids = map
        .awake_mobs
        .ids_with_changed(&map.mobs, &map.changed_mobs, |mob| {
            mob.kind == MobKind::ThrownPearl
        });
    for id in ids {
        let Some(mut pearl) = map.mobs.remove(&id) else {
            continue;
        };
        if step(&mut pearl, map, time.delta_secs(), damage) {
            map.changed_mobs.insert(id);
            map.moved_projectiles.insert(id);
            map.mobs.insert(id, pearl);
        } else {
            map.changed_mobs.remove(&id);
            map.moved_projectiles.remove(&id);
            // drawn on to where it landed
            map.mob_ends.insert(
                id,
                MobEnd {
                    tick,
                    at: pearl.position,
                },
            );
        }
    }
}

/// Whether `player` may still be taken where its pearl lands: alive and in this world.
fn may_land(player: Option<&Player>) -> bool {
    player.is_some_and(|player| !player.is_dead())
}

/// One step of `pearl`. Returns whether it flies on.
fn step(pearl: &mut ServerMob, map: &mut ServerWorldMap, delta: f32, damage: u32) -> bool {
    let Some(mut flight) = pearl.pearl else {
        return false;
    };
    if flight.ticks >= PEARL_LIFE_TICKS
        || !pearl.position.is_finite()
        || !pearl.velocity.is_finite()
        || !is_terrain_loaded(pearl.position, &map.chunks)
        || !may_land(map.players.get(&flight.thrower))
    {
        return false;
    }
    flight.ticks += 1;
    pearl.pearl = Some(flight);
    let half = Vec3::splat(PEARL_HALF);
    let pull = pull_on(&map.chunks, pearl.position, half, PEARL_GRAVITY);
    // What it may hit: the players, but its thrower as it leaves its hand, and the mobs
    let safe = flight.ticks <= THROWER_SAFE_TICKS;
    let bodies: Vec<Aabb3d> = map
        .players
        .values()
        .filter(|player| is_prey(player) && !(safe && player.id == flight.thrower))
        .map(|player| Aabb3d::new(player.position, player.half_size()))
        .chain(
            map.mobs
                .values()
                .filter(|mob| !mob.kind.is_projectile())
                .map(|mob| {
                    Aabb3d::new(
                        mob.position,
                        Vec3::new(mob.width, mob.height, mob.depth) / 2.0,
                    )
                }),
        )
        .collect();
    let (position, velocity) = (&mut pearl.position, &mut pearl.velocity);
    match fly(position, velocity, pull, delta, &map.chunks, &bodies) {
        PearlStep::Flying => true,
        PearlStep::Passed => {
            pearl.passes = pearl.passes.wrapping_add(1);
            true
        }
        PearlStep::Landed { at, hit } => {
            land(map, flight.thrower, at, hit, damage);
            false
        }
    }
}

/// A pearl of `thrower` landed at `at` on `hit`: the thrower comes to the room nearest
/// (`pearl::landing_spot`), keeps where it looks, loses its fall, and is hurt by `damage`. No room
/// there, nothing happens.
fn land(map: &mut ServerWorldMap, thrower: PlayerId, at: Vec3, hit: PearlHit, damage: u32) {
    let Some(player) = map.players.get(&thrower).filter(|p| !p.is_dead()) else {
        return;
    };
    let Some(centre) = landing_spot(&map.chunks, at, hit, player.half_size()) else {
        return;
    };
    let Some(player) = map.players.get_mut(&thrower) else {
        return;
    };
    teleport(player, centre);
    player.hurt(damage, DamageSource::Fall);
}

/// Moves `player` so that its box is centred on `centre`, still and with no fall, as `/tp` does
/// (`Player::teleport`), in its gravity: the server's acknowledgement carries it, and the client
/// resumes its prediction from there. The rest of its movement state, the wait before the next
/// pearl among it, stays.
pub fn teleport(player: &mut Player, centre: Vec3) {
    let gravity = player.gravity;
    player.teleport(centre, gravity);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::math::IVec3;
    use bevy::prelude::{Transform, World};
    use shared::players::game_mode::MAX_HEALTH;
    use shared::world::{BlockId, ChunkMap};
    use shared::TICKS_PER_SECOND;
    use std::time::Duration;

    /// A floor with its top at y = 1 and a wall across x = 12, the thrower at x = 0.5.
    fn world() -> World {
        let mut map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::new(-96, -16, -40), IVec3::new(39, 31, 39)),
            ..Default::default()
        };
        map.chunks.fill_box(
            IVec3::new(-96, 0, -40),
            IVec3::new(39, 0, 39),
            BlockId::Stone,
        );
        map.chunks
            .fill_box(IVec3::new(12, 1, -5), IVec3::new(12, 6, 5), BlockId::Stone);
        let mut player = Player::new(1, "thrower".into(), Vec3::ZERO, Transform::default());
        player.position = Vec3::new(0.5, 1.0 + player.height / 2.0, 0.5);
        map.players.insert(1, player);
        let mut world = World::new();
        world.insert_resource(map);
        let mut time = Time::<Fixed>::default();
        time.advance_by(Duration::from_secs_f64(1.0 / TICKS_PER_SECOND as f64));
        world.insert_resource(time);
        world
    }

    fn throw(world: &mut World, direction: Vec3, ticks: u32) {
        let mut map = world.resource_mut::<ServerWorldMap>();
        let eyes = map.players[&1].standing_eyes();
        let thrown = PearlThrow {
            direction: direction.normalize(),
            carried: Vec3::ZERO,
        };
        map.mobs.insert(9, pearl(1, eyes, thrown));
        run(world, ticks);
    }

    fn run(world: &mut World, ticks: u32) {
        for _ in 0..ticks {
            world.run_system_once(pearl_system).unwrap();
        }
    }

    fn map(world: &World) -> &ServerWorldMap {
        world.resource::<ServerWorldMap>()
    }

    #[test]
    fn a_pearl_takes_its_thrower_against_the_wall_it_hits_for_a_little_damage() {
        let mut w = world();
        throw(&mut w, Vec3::X, 20);
        assert!(map(&w).mobs.is_empty(), "it landed");
        let thrower = &map(&w).players[&1];
        assert!(
            (10.5..12.0).contains(&thrower.position.x),
            "{}",
            thrower.position
        );
        assert!(thrower.position.x + thrower.half_size().x <= 12.0);
        assert_eq!(
            thrower.health,
            MAX_HEALTH - shared::world::pearl::PEARL_DAMAGE
        );
        assert_eq!(thrower.velocity, Vec3::ZERO);
    }

    #[test]
    fn a_pearl_thrown_up_lands_the_thrower_on_the_ground() {
        let mut w = world();
        // Away from the wall, high: it rises 10 blocks and comes down 50 blocks away in under 3 seconds
        throw(&mut w, Vec3::new(-1.0, 0.6, 0.0), 100);
        assert!(map(&w).mobs.is_empty(), "it landed");
        let thrower = &map(&w).players[&1];
        let feet = thrower.position.y - thrower.half_size().y;
        assert!((1.0..1.05).contains(&feet), "{}", thrower.position);
        assert!(thrower.position.x < -20.0, "{}", thrower.position);
    }

    #[test]
    fn a_pearl_whose_thrower_died_or_left_does_nothing() {
        let mut w = world();
        throw(&mut w, Vec3::X, 2);
        assert_eq!(map(&w).mobs.len(), 1, "it flies");
        let mut state = w.resource_mut::<ServerWorldMap>();
        let thrower = state.players.get_mut(&1).unwrap();
        thrower.hurt(MAX_HEALTH, DamageSource::Void);
        let at = thrower.position;
        run(&mut w, 20);
        assert!(map(&w).mobs.is_empty(), "it is lost");
        assert_eq!(map(&w).players[&1].position, at);

        let mut w = world();
        throw(&mut w, Vec3::X, 2);
        w.resource_mut::<ServerWorldMap>().players.remove(&1);
        run(&mut w, 1);
        assert!(map(&w).mobs.is_empty(), "it is lost");
    }

    #[test]
    fn the_rules_set_the_damage_of_a_pearl() {
        let mut w = world();
        let mut rules = WorldRules::default();
        rules.set_number("rift_pearl_damage", 1);
        w.insert_resource(rules);
        throw(&mut w, Vec3::X, 20);
        assert_eq!(map(&w).players[&1].health, MAX_HEALTH - 1);
    }
}
