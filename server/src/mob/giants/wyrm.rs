//! The Ember Wyrm: a flyer that circles its home high over the ground. Its numbers, at its
//! native size (a wingspan of 20 blocks: `mobs.ron`), are a first guess for the play test.

use std::f32::consts::TAU;

use bevy::math::{Quat, Vec3, Vec3Swizzles};
use shared::world::giants::{Giant, GiantPose};
use shared::world::{world_position_to_chunk_position, ChunkMap, ServerMob};

use super::{ground, speed, Ground};

/// The radius of its circle, in blocks: this, and its size.
pub(super) const CIRCLE: f32 = 24.0;
/// How high over the ground it flies: this, and its size times `HEIGHT_PER_SIZE`.
const HEIGHT: f32 = 16.0;
const HEIGHT_PER_SIZE: f32 = 0.8;
/// How far ahead on its circle it aims, in radians: it turns into the circle smoothly.
const LEAD: f32 = 0.35;
/// How fast it climbs or sinks, as a share of its speed.
const CLIMB: f32 = 0.5;
/// How far down it looks for the ground under it, in blocks.
const GROUND_DEPTH: i32 = 256;

/// One tick of a wyrm: it flies on its circle about its home, at its height over the ground;
/// over a chasm deeper than it looks it keeps its height, and where its chunk is not loaded it
/// hovers.
pub(super) fn fly(mob: &mut ServerMob, giant: &mut Giant, chunks: &ChunkMap, delta: f32) {
    giant.take_pose(GiantPose::Fly);
    let centre = mob.position;
    let home = *giant.mind.home.get_or_insert(centre);
    let radius = CIRCLE + giant.size;
    let speed = speed(mob.kind, giant);
    giant.mind.speed = speed;
    // where it is on the circle, then a little ahead
    let from_home = (centre - home).xz();
    if from_home.length_squared() > 1.0 {
        giant.mind.angle = from_home.y.atan2(from_home.x);
    }
    let aim = giant.mind.angle + LEAD;
    let target = home.xz() + bevy::math::Vec2::new(aim.cos(), aim.sin()) * radius;
    let way = (target - centre.xz()).normalize_or_zero();
    let next = centre + Vec3::new(way.x, 0.0, way.y) * speed * delta;
    let top = centre.y.ceil() as i32 + 1;
    let bottom = top - GROUND_DEPTH;
    // the chunks not loaded are passed as air, the sky it flies in among them
    let height = match ground(chunks, next.xz(), (top, bottom), bottom - 1) {
        Ground::At(floor) => {
            floor as f32 + HEIGHT + giant.size * HEIGHT_PER_SIZE + mob.height / 2.0
        }
        // over a chasm deeper than it looks, it keeps its height
        _ if chunks.is_chunk_loaded(world_position_to_chunk_position(next)) => centre.y,
        // over chunks not loaded: it waits there
        _ => {
            mob.velocity = Vec3::ZERO;
            return;
        }
    };
    let climb = speed * CLIMB * delta;
    let y = centre.y + (height - centre.y).clamp(-climb, climb);
    let to = Vec3::new(next.x, y, next.z);
    mob.velocity = (to - centre) / delta;
    mob.position = to;
    if way != bevy::math::Vec2::ZERO {
        mob.rotation = Quat::from_rotation_y(way.x.atan2(way.y));
    }
    giant.mind.angle = giant.mind.angle.rem_euclid(TAU);
}
