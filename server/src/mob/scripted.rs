//! What the mobs of the kinds of the packs do, once per fixed step after their fall
//! (`behavior::step_mob`): what the mod of their pack last told them (`ServerMob::intent`, set
//! by `mods::think_system`), carried out by the engine's own code. `Stand` stays, `Wander`
//! wanders as an animal (`behavior::wander`), `WalkTo` walks there along the way it finds
//! (`hostile::chase_to`), `FlyTo` flies there in a straight line that the blocks stop
//! (`hostile::fly_to`), and `Attack` goes at the player and strikes them in reach with the
//! `strike` of the kind.

use bevy::platform::collections::HashMap;

use bevy::math::Vec3;
use rand::Rng;
use shared::{
    messages::PlayerId,
    players::Player,
    world::{hostiles::is_prey, ChunkMap, MobAction, MobIntent, MobTarget, ServerMob},
};

use super::behavior::{walk_speed, wander};
use super::hostile::{chase_to, distance, face, fly_to, stand, strike_in_reach};
use super::path::Pathing;

/// A mob this close to the point it walks to, on the horizontal plane, in blocks, has arrived.
/// A flight ends on its point.
const ARRIVED: f32 = 0.25;
/// How near the box of a player a mob told to attack it, of a kind that does not strike, goes,
/// in blocks.
const NO_STRIKE_REACH: f32 = 1.0;

/// One step of `mob`, a mob of a pack kind, doing what its mod told it (`ServerMob::intent`).
/// It faces where it goes; its action is `Walk` while it moves, `Idle` otherwise, and `Attack`
/// while a strike shows. Only a kind of `body: Flyer` flies (`MobKind::flies`): a walker told
/// to fly to a point walks to it instead.
pub(super) fn act(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    players: &mut HashMap<PlayerId, Player>,
    delta: f32,
    rng: &mut impl Rng,
    pathing: &mut Pathing,
) {
    let flies = mob.kind.flies();
    act_as(mob, flies, chunks, players, delta, rng, pathing);
}

/// `act`, for a mob that flies if `flies`, whatever its kind: the tests make a mob of an engine
/// kind fly, as no pack kind can be installed in their process.
fn act_as(
    mob: &mut ServerMob,
    flies: bool,
    chunks: &ChunkMap,
    players: &mut HashMap<PlayerId, Player>,
    delta: f32,
    rng: &mut impl Rng,
    pathing: &mut Pathing,
) {
    match mob.intent {
        MobIntent::Stand => stand_still(mob),
        MobIntent::Wander => {
            mob.route = None;
            wander(mob, chunks, players, delta, rng);
        }
        MobIntent::WalkTo(to) => walk_to(mob, chunks, (to, mob.height), delta, pathing),
        MobIntent::FlyTo(to) if flies => fly(mob, chunks, to, delta),
        MobIntent::FlyTo(to) => walk_to(mob, chunks, (to, mob.height), delta, pathing),
        MobIntent::Attack(player) => {
            attack(mob, flies, chunks, players, player, delta, pathing);
        }
    }
}

/// Stops `mob` where it is.
fn stand_still(mob: &mut ServerMob) {
    (mob.action, mob.target, mob.route) = (MobAction::Idle, MobTarget::None, None);
    stand(mob);
}

/// One step of `mob` on foot toward the box centred on `target.0`, `target.1` tall, along the
/// way it finds; it stands once there.
fn walk_to(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    target: (Vec3, f32),
    delta: f32,
    pathing: &mut Pathing,
) {
    let speed = walk_speed(mob.kind);
    if speed == 0.0 || (target.0 - mob.position).with_y(0.0).length() < ARRIVED {
        return stand_still(mob);
    }
    (mob.action, mob.target) = (MobAction::Walk, MobTarget::None);
    chase_to(mob, chunks, target, speed, delta, pathing);
}

/// One step of `mob` flying straight toward `to` at its walking speed, as far as the blocks let
/// it (`hostile::fly_to`); it stands where it arrived, or where a block stops it.
fn fly(mob: &mut ServerMob, chunks: &ChunkMap, to: Vec3, delta: f32) {
    let speed = walk_speed(mob.kind);
    let start = mob.position;
    if speed > 0.0 {
        fly_to(mob, chunks, to, speed, delta);
    }
    (mob.target, mob.route) = (MobTarget::None, None);
    mob.velocity = Vec3::ZERO;
    let moved = mob.position - start;
    if moved.length_squared() > 1e-8 {
        mob.action = MobAction::Walk;
        face(mob, mob.position + moved);
    } else {
        mob.action = MobAction::Idle;
    }
}

/// One step of `mob` at `player`: it strikes them in reach with the `strike` of its kind, once
/// its cooldown is over, and waits facing them meanwhile; out of reach it flies or walks to
/// them. It stands when `player` is gone, dead or out of harm's way (`is_prey`).
fn attack(
    mob: &mut ServerMob,
    flies: bool,
    chunks: &ChunkMap,
    players: &mut HashMap<PlayerId, Player>,
    player: PlayerId,
    delta: f32,
    pathing: &mut Pathing,
) {
    let Some(player) = players.get_mut(&player).filter(|player| is_prey(player)) else {
        return stand_still(mob);
    };
    let strike = mob.kind.strike();
    if let Some(strike) = &strike {
        if strike_in_reach(mob, player, strike) {
            face(mob, player.position);
            mob.target = MobTarget::None;
            return stand(mob);
        }
    }
    let reach = strike.map_or(NO_STRIKE_REACH, |strike| strike.reach);
    if distance(mob, player) <= reach {
        stand_still(mob);
        return face(mob, player.position);
    }
    if flies {
        fly(mob, chunks, player.position, delta);
    } else {
        walk_to(
            mob,
            chunks,
            (player.position, player.height),
            delta,
            pathing,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob::behavior::apply_gravity;
    use bevy::math::{bounding::Aabb3d, IVec3, Vec3Swizzles};
    use bevy::prelude::Transform;
    use rand::{rngs::StdRng, SeedableRng};
    use shared::players::game_mode::MAX_HEALTH;
    use shared::world::{BlockId, MobKind};
    use shared::TICKS_PER_SECOND;

    const DELTA: f32 = 1.0 / TICKS_PER_SECOND as f32;

    /// Flat stone ground with its top at y = 1, over x, z in -20..20, and the air above it up
    /// to y = 15.
    fn ground() -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-20, -16, -20), IVec3::new(19, 15, 19));
        chunks.fill_box(
            IVec3::new(-20, 0, -20),
            IVec3::new(19, 0, 19),
            BlockId::Stone,
        );
        chunks
    }

    /// A mob of `kind` told `intent`, standing on the ground of `ground` at `(x, z)`.
    fn standing(kind: MobKind, x: f32, z: f32, intent: MobIntent) -> ServerMob {
        ServerMob {
            on_ground: true,
            intent,
            ..ServerMob::new(kind, ServerMob::standing_at(kind, x, 1.0, z))
        }
    }

    /// Runs `ticks` steps of `mob` in `chunks`, as a walker with its gravity if `falls`, else as
    /// a flyer, and calls `each` after every step.
    fn run(
        mob: &mut ServerMob,
        chunks: &ChunkMap,
        players: &mut HashMap<PlayerId, Player>,
        (ticks, falls): (u32, bool),
        mut each: impl FnMut(&ServerMob),
    ) {
        let rng = &mut StdRng::seed_from_u64(7);
        for _ in 0..ticks {
            if falls {
                apply_gravity(mob, chunks, DELTA);
            }
            mob.attack_wait = mob.attack_wait.saturating_sub(1);
            let flies = !falls;
            act_as(
                mob,
                flies,
                chunks,
                players,
                DELTA,
                rng,
                &mut Pathing::default(),
            );
            each(mob);
        }
    }

    fn inside_a_block(mob: &ServerMob, chunks: &ChunkMap) -> bool {
        let half = Vec3::new(mob.width, mob.height, mob.depth) / 2.0;
        chunks.check_collision_box(&Aabb3d::new(mob.position, half))
    }

    // A fox flies at its walking speed, 1.6 blocks a second: 10 blocks take 125 ticks
    #[test]
    fn a_flyer_told_to_fly_to_a_point_reaches_it_in_a_straight_line() {
        let chunks = ground();
        let start = Vec3::new(0.5, 4.0, 0.5);
        let to = Vec3::new(8.5, 10.0, 0.5);
        assert_eq!(start.distance(to), 10.0);
        let mut mob = ServerMob {
            intent: MobIntent::FlyTo(to),
            ..ServerMob::new(MobKind::Fox, start)
        };
        assert_eq!(walk_speed(mob.kind), 1.6);
        let mut lowest = f32::MAX;
        let mut off_line: f32 = 0.0;
        run(
            &mut mob,
            &chunks,
            &mut HashMap::new(),
            (135, false),
            |mob| {
                lowest = lowest.min(mob.position.y);
                let along = (mob.position - start).dot((to - start).normalize());
                let on_line = start + (to - start).normalize() * along;
                off_line = off_line.max(mob.position.distance(on_line));
            },
        );
        assert!(mob.position.distance(to) < 0.3, "{}", mob.position);
        assert!(lowest >= start.y, "{lowest}");
        assert!(off_line < 1e-3, "{off_line}");
        assert_eq!(mob.action, MobAction::Idle, "there");
        // it faces +x, where it went
        assert!((mob.rotation * Vec3::Z).x > 0.99, "{:?}", mob.rotation);
    }

    #[test]
    fn a_flyer_stops_against_a_wall() {
        let mut chunks = ground();
        chunks.fill_box(IVec3::new(4, 1, -20), IVec3::new(4, 15, 19), BlockId::Stone);
        let start = Vec3::new(0.5, 4.0, 0.5);
        let mut mob = ServerMob {
            intent: MobIntent::FlyTo(Vec3::new(8.5, 4.0, 0.5)),
            ..ServerMob::new(MobKind::Fox, start)
        };
        let mut ever_inside = false;
        run(
            &mut mob,
            &chunks,
            &mut HashMap::new(),
            (100, false),
            |mob| {
                ever_inside |= inside_a_block(mob, &chunks);
            },
        );
        assert!(!ever_inside);
        let front = 4.0 - mob.width / 2.0;
        assert!(
            mob.position.x <= front && mob.position.x > front - 0.1,
            "{}",
            mob.position
        );
        assert_eq!(mob.position.yz(), start.yz());
        assert_eq!(mob.action, MobAction::Idle, "stopped");
    }

    #[test]
    fn a_walker_told_to_fly_to_a_point_in_the_air_walks_under_it() {
        let chunks = ground();
        let to = Vec3::new(6.5, 8.0, 0.5);
        let mut mob = standing(MobKind::Fox, 0.5, 0.5, MobIntent::FlyTo(to));
        let ground_y = mob.position.y;
        let mut highest = f32::MIN;
        run(&mut mob, &chunks, &mut HashMap::new(), (120, true), |mob| {
            highest = highest.max(mob.position.y);
        });
        assert!(highest < ground_y + 0.01, "it rose to {highest}");
        assert!((mob.position - to).xz().length() < 0.5, "{}", mob.position);
    }

    #[test]
    fn a_walker_told_to_walk_to_a_point_goes_around_a_block() {
        let mut chunks = ground();
        // a wall two blocks high, too high to jump, from z = -3 to 3
        chunks.fill_box(IVec3::new(3, 1, -3), IVec3::new(3, 2, 3), BlockId::Stone);
        let to = ServerMob::standing_at(MobKind::Fox, 6.5, 1.0, 0.5);
        let mut mob = standing(MobKind::Fox, 0.5, 0.5, MobIntent::WalkTo(to));
        let mut walked = false;
        let mut went_round = false;
        run(&mut mob, &chunks, &mut HashMap::new(), (300, true), |mob| {
            walked |= mob.action == MobAction::Walk;
            went_round |= mob.position.z.abs() > 3.0;
        });
        assert!(walked);
        assert!(went_round, "round the wall");
        assert!(
            (mob.position - to).xz().length() < 0.5,
            "{} for {to}",
            mob.position
        );
        assert_eq!(mob.action, MobAction::Idle, "there");
    }

    #[test]
    fn a_mob_told_to_stand_does_not_move() {
        let chunks = ground();
        let mut mob = ServerMob {
            // walking somewhere, as a mob that wanders would go on doing
            action: MobAction::Walk,
            action_ticks: 200,
            target: MobTarget::Position(Vec3::new(9.5, 1.0, 0.5)),
            velocity: Vec3::new(1.6, 0.0, 0.0),
            ..standing(MobKind::Fox, 0.5, 0.5, MobIntent::Stand)
        };
        let start = mob.position;
        run(&mut mob, &chunks, &mut HashMap::new(), (60, true), |_| {});
        assert_eq!(mob.position, start);
        assert_eq!(mob.action, MobAction::Idle);
        // a flyer, in the air
        let mut moth = ServerMob {
            intent: MobIntent::Stand,
            ..ServerMob::new(MobKind::Fox, Vec3::new(0.5, 6.0, 0.5))
        };
        run(&mut moth, &chunks, &mut HashMap::new(), (60, false), |_| {});
        assert_eq!(moth.position, Vec3::new(0.5, 6.0, 0.5));
    }

    #[test]
    fn a_mob_told_to_attack_strikes_its_player_within_reach() {
        let chunks = ground();
        let mut player = Player::new(1, "p1".into(), Vec3::ZERO, Transform::default());
        player.position = Vec3::new(4.5, 1.0 + player.height / 2.0, 0.5);
        let full = player.health;
        let mut players = HashMap::from([(1, player)]);
        // a kind with a strike: the Gnawer bites for 2 within 1 block
        let mut mob = standing(MobKind::Gnawer, 0.5, 0.5, MobIntent::Attack(1));
        let strike = mob.kind.strike().expect("a gnawer strikes");
        let mut struck = false;
        run(&mut mob, &chunks, &mut players, (120, true), |mob| {
            struck |= mob.action == MobAction::Attack;
        });
        assert!(struck);
        assert!(
            players[&1].health <= full - strike.damage,
            "{}",
            mob.position
        );
        assert!(distance(&mob, &players[&1]) <= strike.reach);

        // a player who left: it stands
        players.clear();
        let at = mob.position;
        run(&mut mob, &chunks, &mut players, (20, true), |_| {});
        assert_eq!(mob.position.xz(), at.xz());
        assert_eq!(mob.action, MobAction::Idle);
    }

    #[test]
    fn a_mob_told_to_attack_a_player_under_a_spawn_shield_neither_hurts_nor_pushes_it() {
        let chunks = ground();
        // a kind whose blow pushes: the Shardling's
        let struck = |immune: bool| {
            let mut player = Player::new(1, "p1".into(), Vec3::ZERO, Transform::default());
            player.position = Vec3::new(1.5, 1.0 + player.height / 2.0, 0.5);
            player.damage_immune = immune;
            let mut players = HashMap::from([(1, player)]);
            let mut mob = standing(MobKind::Shardling, 0.5, 0.5, MobIntent::Attack(1));
            let mut swung = false;
            run(&mut mob, &chunks, &mut players, (60, true), |mob| {
                swung |= mob.action == MobAction::Attack;
            });
            assert!(swung, "it strikes");
            players.remove(&1).unwrap()
        };
        let bare = struck(false);
        assert!(bare.health < MAX_HEALTH && bare.velocity != Vec3::ZERO);
        let shielded = struck(true);
        assert_eq!(shielded.health, MAX_HEALTH);
        assert_eq!(shielded.velocity, Vec3::ZERO, "not pushed");
    }
}
