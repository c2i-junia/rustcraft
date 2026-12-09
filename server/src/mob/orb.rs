//! The orb of ether (`MobKind::EtherOrb`), the ball of The Orb (`docs/design/orb.md`): it has no
//! will and nothing hurts it. It falls lightly, bounces off the blocks, rolls and slows on the
//! ground; the spells push it (`struck`, from `spells::bodies` and the blows of `combat::wound`),
//! and so do the bodies of the players who run into it (`step`). A rime freezes it where it is,
//! in the air too (the hexes of `behavior::step_mobs`), an updraft lifts it
//! (`spells::lift_mobs`). It remembers who touched it last (`ServerMob::touched`), which the mods
//! read for the goals.

use bevy::math::Vec3;
use bevy::platform::collections::HashMap;
use bevy::prelude::Quat;
use shared::messages::PlayerId;
use shared::players::Player;
use shared::world::{ChunkMap, ServerMob};

use super::behavior::collides_at;

/// How fast the orb falls, in blocks/s²: lighter than a body.
pub const GRAVITY: f32 = 17.0;
/// The share of its speed the orb keeps across a bounce off the ground, and off a wall.
pub const GROUND_BOUNCE: f32 = 0.55;
pub const WALL_BOUNCE: f32 = 0.72;
/// Below this speed into the ground, in blocks/s, the orb stops bouncing and rolls.
pub const REST_SPEED: f32 = 2.2;
/// How much speed the orb loses a second as it rolls, in blocks/s, and the share it loses to
/// the air.
pub const ROLL_FRICTION: f32 = 3.2;
pub const AIR_DRAG: f32 = 0.18;
/// The orb's top speed, in blocks/s.
pub const MAX_SPEED: f32 = 38.0;
/// How much more a spell throws the orb than a mob, and the share of the push it rises by: a
/// shot lifts it off the grass.
pub const SPELL_PUSH: f32 = 1.35;
pub const SPELL_LOFT: f32 = 0.22;
/// A player running into the orb gives it its own speed times this, and at least
/// `BODY_PUSH_MIN`, and lifts it a little.
pub const BODY_PUSH: f32 = 1.5;
pub const BODY_PUSH_MIN: f32 = 4.0;
pub const BODY_LIFT: f32 = 2.5;
/// How far a body reaches the orb beyond their boxes touching, in blocks.
const BODY_REACH: f32 = 0.15;
/// The longest move tested at once, in blocks: the orb never goes through a block.
const MAX_STEP: f32 = 0.2;
/// How fast water lifts the orb, in blocks/s², and the share of its speed it keeps a second
/// there.
const BUOYANCY: f32 = 30.0;
const WATER_DRAG: f32 = 0.85;

/// The orb is struck by `striker`, a spell or a blow pushing it by `push`: it takes the push on
/// its speed, a little lifted, unless frozen, and remembers who struck it.
pub fn struck(mob: &mut ServerMob, striker: PlayerId, push: Vec3) {
    mob.touched = Some((striker, 0));
    // it never burns
    mob.hex.burning = 0;
    if mob.hex.frozen > 0 || mob.pinned || !push.is_finite() {
        return;
    }
    let push = push * SPELL_PUSH;
    let loft = push.with_y(0.0).length() * SPELL_LOFT;
    mob.velocity = (mob.velocity + push + Vec3::Y * loft).clamp_length_max(MAX_SPEED);
    mob.on_ground = false;
}

/// One step of the orb: the players who run into it push it, then it falls, flies, bounces and
/// rolls, turning as it goes.
pub fn step(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    players: &HashMap<PlayerId, Player>,
    delta: f32,
) {
    if let Some((_, ticks)) = &mut mob.touched {
        *ticks = ticks.saturating_add(1);
    }
    bodies(mob, players);
    unstick(mob, chunks);
    let wet = super::behavior::is_in_water(chunks, mob.position);
    if wet {
        mob.velocity.y += BUOYANCY * delta;
        mob.velocity *= 1.0 - WATER_DRAG * delta;
    } else {
        mob.velocity.y -= GRAVITY * delta;
        mob.velocity *= 1.0 - AIR_DRAG * delta;
    }
    if mob.on_ground {
        let flat = mob.velocity.with_y(0.0);
        let speed = flat.length();
        let slowed = (speed - ROLL_FRICTION * delta).max(0.0);
        if speed > 0.0 {
            mob.velocity = (flat * (slowed / speed)).with_y(mob.velocity.y);
        }
    }
    mob.velocity = mob.velocity.clamp_length_max(MAX_SPEED);
    let before = mob.position;
    fly(mob, chunks, delta);
    roll(mob, mob.position - before);
}

/// An orb caught in a block (one a mod put there) rises out of it, by up to two blocks.
fn unstick(mob: &mut ServerMob, chunks: &ChunkMap) {
    if !collides_at(mob, chunks, mob.position) {
        return;
    }
    for step in 1..=8 {
        let up = mob.position + Vec3::Y * (step as f32 * 0.25);
        if !collides_at(mob, chunks, up) {
            mob.position = up;
            mob.velocity.y = mob.velocity.y.max(0.0);
            return;
        }
    }
}

/// The players whose bodies meet the orb push it away from them.
fn bodies(mob: &mut ServerMob, players: &HashMap<PlayerId, Player>) {
    let radius = mob.width / 2.0;
    for player in players.values() {
        if player.is_dead() || player.is_flying || !player.position.is_finite() {
            continue;
        }
        let half = player.half_size();
        let nearest = mob
            .position
            .clamp(player.position - half, player.position + half);
        let offset = mob.position - nearest;
        if offset.length() > radius + BODY_REACH {
            continue;
        }
        // away from the body, along the ground: a body pushes, it does not throw up
        let away = offset
            .with_y(0.0)
            .try_normalize()
            .or_else(|| (mob.position - player.position).with_y(0.0).try_normalize())
            .unwrap_or(Vec3::X);
        let speed = player.velocity.with_y(0.0).dot(away).max(0.0);
        let wanted = (speed * BODY_PUSH).max(BODY_PUSH_MIN);
        let along = mob.velocity.dot(away);
        if along < wanted {
            mob.velocity += away * (wanted - along);
            if mob.on_ground {
                mob.velocity.y = mob.velocity.y.max(BODY_LIFT);
                mob.on_ground = false;
            }
        }
        mob.touched = Some((player.id, 0));
    }
}

/// Moves the orb by its speed, axis by axis and by steps of `MAX_STEP`: a block in the way turns
/// the speed of that axis back, less some; the ground stops a slow fall and the orb rolls on it.
fn fly(mob: &mut ServerMob, chunks: &ChunkMap, delta: f32) {
    let motion = mob.velocity * delta;
    let steps = (motion.abs().max_element() / MAX_STEP).ceil().max(1.0) as u32;
    let mut grounded = false;
    for _ in 0..steps {
        for axis in [Vec3::Y, Vec3::X, Vec3::Z] {
            let along = mob.velocity.dot(axis) * delta / steps as f32;
            if along == 0.0 {
                continue;
            }
            let moved = mob.position + axis * along;
            if !collides_at(mob, chunks, moved) {
                mob.position = moved;
                continue;
            }
            let speed = mob.velocity.dot(axis);
            let landing = axis == Vec3::Y && speed < 0.0;
            let bounce = if axis == Vec3::Y {
                GROUND_BOUNCE
            } else {
                WALL_BOUNCE
            };
            let back = if landing && -speed < REST_SPEED {
                0.0
            } else {
                -speed * bounce
            };
            mob.velocity = mob.velocity - axis * speed + axis * back;
            grounded |= landing;
        }
    }
    // resting on the ground: a block right under it
    mob.on_ground = grounded
        || mob.velocity.y <= 0.0 && collides_at(mob, chunks, mob.position - Vec3::Y * 0.05);
    if mob.on_ground && mob.velocity.y < 0.0 {
        mob.velocity.y = 0.0;
    }
}

/// Turns the orb as it rolls `moved` along the ground, or spins on in the air, for the clients
/// to see it turn.
fn roll(mob: &mut ServerMob, moved: Vec3) {
    let flat = moved.with_y(0.0);
    let distance = flat.length();
    if distance < 1e-4 {
        return;
    }
    let axis = Vec3::Y.cross(flat / distance);
    let angle = distance / (mob.width / 2.0);
    mob.rotation = (Quat::from_axis_angle(axis, angle) * mob.rotation).normalize();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::IVec3;
    use bevy::prelude::Transform;
    use shared::world::{BlockId, MobKind};

    /// A floor of stone at y 64, 40 blocks across, and a wall at x 10 from it up.
    fn pitch() -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-32, 48, -32), IVec3::new(31, 95, 31));
        chunks.fill_box(
            IVec3::new(-20, 64, -20),
            IVec3::new(19, 64, 19),
            BlockId::Stone,
        );
        chunks.fill_box(
            IVec3::new(10, 65, -20),
            IVec3::new(10, 69, 19),
            BlockId::Stone,
        );
        chunks
    }

    fn orb(at: Vec3) -> ServerMob {
        ServerMob::new(MobKind::EtherOrb, at)
    }

    fn run(mob: &mut ServerMob, chunks: &ChunkMap, ticks: u32) {
        let players = HashMap::new();
        for _ in 0..ticks {
            step(mob, chunks, &players, 0.05);
        }
    }

    #[test]
    fn it_falls_bounces_and_comes_to_rest_on_the_ground() {
        let chunks = pitch();
        let mut mob = orb(Vec3::new(0.5, 75.0, 0.5));
        let mut bounced = false;
        let players = HashMap::new();
        let mut fell = false;
        for _ in 0..200 {
            let before = mob.velocity.y;
            step(&mut mob, &chunks, &players, 0.05);
            fell |= before < -3.0;
            bounced |= fell && mob.velocity.y > 1.0;
        }
        assert!(bounced, "it bounced off the ground");
        assert!(mob.on_ground);
        // its bottom on the stone's top, 65
        let bottom = mob.position.y - mob.height / 2.0;
        assert!((bottom - 65.0).abs() < 0.1, "bottom {bottom}");
    }

    #[test]
    fn it_rolls_then_stops() {
        let chunks = pitch();
        let mut mob = orb(Vec3::new(0.5, 65.5, 0.5));
        run(&mut mob, &chunks, 10);
        mob.velocity = Vec3::new(0.0, 0.0, 6.0);
        run(&mut mob, &chunks, 100);
        assert!(mob.position.z > 3.0, "it rolled: {}", mob.position.z);
        assert!(mob.velocity.length() < 0.01, "it stopped: {}", mob.velocity);
        assert_ne!(mob.rotation, Quat::IDENTITY, "it turned as it rolled");
    }

    #[test]
    fn a_wall_throws_it_back() {
        let chunks = pitch();
        let mut mob = orb(Vec3::new(5.5, 66.0, 0.5));
        mob.velocity = Vec3::new(15.0, 0.0, 0.0);
        run(&mut mob, &chunks, 20);
        assert!(mob.velocity.x < -3.0, "it bounced back: {}", mob.velocity);
        assert!(mob.position.x < 10.0 - mob.width / 2.0 + 0.01);
    }

    #[test]
    fn a_spell_throws_it_lifted_and_names_its_caster() {
        let chunks = pitch();
        let mut mob = orb(Vec3::new(0.5, 65.5, 0.5));
        run(&mut mob, &chunks, 5);
        struck(&mut mob, 7, Vec3::new(10.0, 0.0, 0.0));
        assert!(mob.velocity.x > 10.0);
        assert!(mob.velocity.y > 1.0, "a shot lifts it");
        assert_eq!(mob.touched, Some((7, 0)));
        run(&mut mob, &chunks, 3);
        assert_eq!(mob.touched, Some((7, 3)), "it counts the ticks since");
    }

    #[test]
    fn an_orb_caught_in_a_block_rises_out_of_it() {
        let chunks = pitch();
        let mut mob = orb(Vec3::new(0.5, 64.6, 0.5));
        run(&mut mob, &chunks, 3);
        let bottom = mob.position.y - mob.height / 2.0;
        assert!(bottom >= 64.99, "bottom {bottom}");
    }

    #[test]
    fn a_frozen_orb_takes_no_push() {
        let mut mob = orb(Vec3::new(0.5, 70.0, 0.5));
        mob.hex.freeze(40);
        struck(&mut mob, 7, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(mob.velocity, Vec3::ZERO);
        assert_eq!(mob.touched, Some((7, 0)), "it was touched all the same");
    }

    #[test]
    fn a_player_running_into_it_pushes_it_away() {
        let chunks = pitch();
        let mut mob = orb(Vec3::new(0.5, 65.5, 0.5));
        run(&mut mob, &chunks, 5);
        let mut player = Player::new(
            3,
            "runner".into(),
            Vec3::new(-0.2, 65.9, 0.5),
            Transform::default(),
        );
        player.velocity = Vec3::new(5.0, 0.0, 0.0);
        let players = HashMap::from([(3, player)]);
        step(&mut mob, &chunks, &players, 0.05);
        assert!(
            mob.velocity.x >= 5.0,
            "it took the runner's speed: {}",
            mob.velocity
        );
        assert_eq!(mob.touched.map(|(who, _)| who), Some(3));
    }
}
