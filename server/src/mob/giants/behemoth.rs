//! The Stone Behemoth: a walker on four feet that trots in short walks and grazes between them.
//! Territorial: a player too close, or a blow, angers it. Angry, it **roars**, pawing the ground
//! (its front hooves slam), then **charges**: it runs straight at where its prey was, much
//! faster than it walks, crushing what its size breaks in the box before its head (a road
//! through a forest) and throwing the players it meets high and far. A charge that meets what it
//! cannot break, or a wall too high, **stuns** it a while: its weak moment, when blows strike
//! it twice as hard (`STUNNED_BLOW`, `giants::blow_on`). Dead, it falls on its side.
//!
//! Its numbers, at its native size (12 blocks: `mobs.ron`), are a first guess for the play test,
//! all here. The times and points of its clips are those of `StoneBehemoth.glb`
//! (`tools/assetgen/giants/behemoth.py`); points are in its model's axes (`left`, `up`,
//! `forward`: `giants::model_point`).

use bevy::math::{Vec2, Vec3, Vec3Swizzles};
use rand::Rng;
use shared::players::Player;
use shared::world::giants::{model_point, Giant, GiantBlow, GiantPose, QuakeKind};
use shared::world::{MobId, MobTarget, ServerMob};

use super::crush::{self, Region};
use super::fight::{self, Act, Around, Dying, FallClip, Fight};
use super::{speed, stand, stride, wander, Footfall, Stride, Walker};

/// Its feet, beside and before its centre, and how it wanders.
pub(super) const WALKER: Walker = Walker {
    // a trot: the diagonal pairs land together, one pair at each half of its stride
    landings: [
        &[Vec2::new(2.6, 5.0), Vec2::new(-2.6, -5.0)],
        &[Vec2::new(-2.6, 5.0), Vec2::new(2.6, -5.0)],
    ],
    foot: 1.5,
    knee: 4.0,
    goal: 20.0..=80.0,
    // it grazes, idle, a long while
    pause_ticks: 100..=400,
    roar_chance: 0.1,
};

/// How many times harder a blow strikes it while it is stunned.
pub const STUNNED_BLOW: u32 = 2;

// What angers it.

/// A player within this of its centre, along the ground (blocks at its native size, and
/// `TERRITORY_MARGIN` blocks more), is too close.
const TERRITORY: f32 = 10.0;
const TERRITORY_MARGIN: f32 = 6.0;
/// How far its prey may go before it forgets it, in blocks, and its size.
const FORGET: f32 = 96.0;
/// How near to facing its prey it turns before it roars and charges, in radians.
const FACING: f32 = 0.25;
/// Seconds it stands between a charge and the next, at its native tempo.
const REST_SECONDS: f32 = 2.0;

// Its clips, in seconds at its native tempo.

const ROAR: f32 = 2.5;
/// In its roar its front hooves slam the ground at `PAW_AT`, at `FRONT_HOOVES`.
const PAW_AT: f32 = 1.58;
const FRONT_HOOVES: [Vec3; 2] = [Vec3::new(2.6, 0.0, 5.0), Vec3::new(-2.6, 0.0, 5.0)];
const FALL: FallClip = FallClip {
    length: 2.5,
    crash: 1.2,
};

// Its charge.

/// How fast it charges at its native size, in blocks a second: its gallop, 8 blocks a cycle of
/// 0.75 s; it grows with its scale as its walk does (`giants::speed`).
const CHARGE_SPEED: f32 = 10.7;
/// How far past where its prey was it runs, in blocks at its native size; the longest charge,
/// in seconds.
const OVERSHOOT: f32 = 8.0;
const CHARGE_SECONDS: f32 = 6.0;
/// The box before its head that its charge drives through: from `HEAD_FROM` to `HEAD_TO` ahead
/// of its centre, `HEAD_HALF_WIDTH` to each side, from `HEAD_LOW` above its feet (it steps over
/// what is lower) to `HEAD_HIGH` (blocks at its native size).
const HEAD_FROM: f32 = 4.0;
const HEAD_TO: f32 = 10.5;
const HEAD_HALF_WIDTH: f32 = 4.0;
const HEAD_LOW: f32 = 3.0;
const HEAD_HIGH: f32 = 11.0;
/// Its damage at the native size (`fight::damage`), and its throw along the ground and up,
/// blocks a second: high and far.
const CHARGE_DAMAGE: f32 = 8.0;
const CHARGE_THROW: (f32, f32) = (18.0, 16.0);
/// How long it stays stunned, in seconds at its native tempo.
const STUN_SECONDS: f32 = 4.0;

/// One tick of a behemoth: dead, it falls; angry, it roars and charges; else it wanders.
pub(super) fn step(
    id: MobId,
    mob: &mut ServerMob,
    giant: &mut Giant,
    fight: &mut Fight,
    around: &mut Around,
    rng: &mut impl Rng,
    footfalls: &mut Vec<Footfall>,
) {
    let delta = around.delta;
    if mob.damage >= mob.max_health() {
        stand(mob, giant, around.chunks, delta);
        match fight::dying(mob, giant, fight, &FALL) {
            Dying::Falling => {}
            Dying::Crashed => around.quake(mob.position, giant.size, QuakeKind::Crash),
            Dying::Over => around.deeds.ended.push(id),
        }
        return;
    }
    let kind = mob.kind;
    let (scale, tempo) = (giant.scale(kind), giant.tempo(kind));
    let feet = fight::feet(mob);
    fight.rest = fight.rest.saturating_sub(1);

    // a player too close angers it
    if matches!(mob.target, MobTarget::None) {
        let reach = TERRITORY * scale + TERRITORY_MARGIN;
        let close = fight::nearest_prey(around, feet, |player| {
            fight::across(player, feet) <= reach
                && (player.position.y - mob.position.y).abs() <= giant.size
        });
        if let Some(player) = close {
            mob.target = MobTarget::Player(player);
        }
    }

    match fight.act {
        Act::Plays(GiantPose::Roar) => {
            stand(mob, giant, around.chunks, delta);
            if fight.at(PAW_AT, tempo) {
                for hoof in FRONT_HOOVES {
                    let hoof = model_point(feet, mob.rotation, scale, hoof);
                    around.quake(hoof, giant.size / 2.0, QuakeKind::Slam);
                }
            }
            fight.clock += 1;
            if fight.past(ROAR, tempo) {
                // it charges at where its prey is now, and on past it
                let prey = match mob.target {
                    MobTarget::Player(id) => around.players.get(&id).map(|player| player.position),
                    _ => None,
                };
                let Some(prey) = prey else {
                    fight.calm(mob);
                    giant.take_pose(GiantPose::Idle);
                    return;
                };
                let way = (prey - feet)
                    .with_y(0.0)
                    .normalize_or(mob.rotation * Vec3::Z);
                let distance = (prey - feet).xz().length();
                fight.target = Some(feet + way * (distance + OVERSHOOT * scale));
                fight.begin(Act::Charge, giant, GiantPose::Charge);
            }
            return;
        }
        Act::Charge => {
            charge(mob, giant, fight, around, footfalls);
            return;
        }
        Act::Stunned => {
            stand(mob, giant, around.chunks, delta);
            fight.clock += 1;
            if fight.past(STUN_SECONDS, tempo) {
                fight.act = Act::Calm;
                fight.rest = fight::ticks(REST_SECONDS, tempo);
                giant.take_pose(GiantPose::Idle);
            }
            return;
        }
        _ => {}
    }

    let forget = FORGET + giant.size;
    let Some(prey) = fight::prey(mob, fight, around, forget) else {
        wander(mob, giant, around.chunks, delta, rng, &WALKER, footfalls);
        return;
    };
    giant.mind.goal = None;
    giant.mind.wait = 0;
    stand(mob, giant, around.chunks, delta);
    let turn = super::turn_step(kind, giant, delta);
    let off = fight::turn_toward(&mut mob.rotation, feet, prey, turn);
    giant.take_pose(GiantPose::Idle);
    if fight.rest == 0 && off <= FACING {
        fight.begin(Act::Plays(GiantPose::Roar), giant, GiantPose::Roar);
    }
}

/// The box before the head of a charging behemoth (`HEAD_FROM`...).
fn head(mob: &ServerMob, scale: f32) -> Region {
    let feet = fight::feet(mob);
    let local = Vec3::new(
        0.0,
        (HEAD_LOW + HEAD_HIGH) / 2.0,
        (HEAD_FROM + HEAD_TO) / 2.0,
    );
    Region {
        centre: model_point(feet, mob.rotation, scale, local),
        rotation: mob.rotation,
        half: Vec3::new(
            HEAD_HALF_WIDTH,
            (HEAD_HIGH - HEAD_LOW) / 2.0,
            (HEAD_TO - HEAD_FROM) / 2.0,
        ) * scale,
    }
}

/// One tick of a charge: what stops it stuns it; what its size breaks before its head is
/// crushed; the players it meets are hurt and thrown; it gallops on to `Fight::target`, and once
/// there, or after `CHARGE_SECONDS`, or at an edge, it stops and rests.
fn charge(
    mob: &mut ServerMob,
    giant: &mut Giant,
    fight: &mut Fight,
    around: &mut Around,
    footfalls: &mut Vec<Footfall>,
) {
    let kind = mob.kind;
    let (scale, tempo, size) = (giant.scale(kind), giant.tempo(kind), giant.size);
    let delta = around.delta;
    fight.clock += 1;
    let region = head(mob, scale);
    if crush::stops(around.chunks, &region, size) {
        stun(mob, giant, fight, around, &region);
        return;
    }
    around.crush(|chunks, backlog| crush::boxed(chunks, backlog, &region, size));
    let body = Region {
        centre: mob.position,
        rotation: mob.rotation,
        half: Vec3::new(mob.width, mob.height, mob.depth) / 2.0,
    };
    let from = fight::feet(mob);
    fight::strike(
        around,
        fight,
        (kind, scale, GiantBlow::Charge),
        |player: &Player| region.holds(player.position, 1.0) || body.holds(player.position, 1.0),
        (CHARGE_DAMAGE, from, CHARGE_THROW),
    );
    let Some(target) = fight.target else {
        fight.act = Act::Calm;
        return;
    };
    let speed = speed(kind, giant) * CHARGE_SPEED / kind.walk_speed().max(1e-3);
    let went = stride(
        mob,
        giant,
        around.chunks,
        delta,
        &WALKER,
        (target, speed, GiantPose::Charge),
        footfalls,
    );
    match went {
        Stride::Went if !fight.past(CHARGE_SECONDS, tempo) => {}
        Stride::Wall => stun(mob, giant, fight, around, &region),
        _ => {
            fight.act = Act::Calm;
            fight.target = None;
            fight.rest = fight::ticks(REST_SECONDS, tempo);
            mob.velocity = Vec3::ZERO;
            giant.mind.speed = 0.0;
            giant.take_pose(GiantPose::Idle);
        }
    }
}

/// The charge met what it could not break: the behemoth stops dead, stunned, and the ground
/// shakes where its head struck.
fn stun(
    mob: &mut ServerMob,
    giant: &mut Giant,
    fight: &mut Fight,
    around: &mut Around,
    region: &Region,
) {
    mob.velocity = Vec3::ZERO;
    giant.mind.speed = 0.0;
    fight.target = None;
    around.quake(region.centre, giant.size / 2.0, QuakeKind::Slam);
    fight.begin(Act::Stunned, giant, GiantPose::Stunned);
}
