//! The Cairn Titan: a walker on two feet that roams far, stopping to look around. Neutral: a
//! blow, or a player standing at its feet a while, angers it at that player. Angry, it roars,
//! then picks its attack by how far its prey is: it **stomps** a prey at its feet (a slam that
//! hurts and throws, a crater, a quake), **sweeps** its fist through one in mid range (crushing
//! what the fist goes through, throwing far), and **throws** a boulder at one farther (it digs it
//! out of the ground before it, leaving a hole: `MobKind::Boulder`, flown by `fly_boulder`,
//! bursts where it lands). Farther still it walks to its prey; once the prey is gone it calms
//! down. Dead, it falls forward, and its body becomes a *cairn* (`cairn`).
//!
//! Its numbers, at its native size (16 blocks: `mobs.ron`), are a first guess for the play test,
//! all here. The times and points of its clips are those of `CairnTitan.glb`
//! (`tools/assetgen/giants/titan.py`); points are in its model's axes (`left`, `up`,
//! `forward`: `giants::model_point`).

use bevy::math::{IVec3, Quat, Vec2, Vec3, Vec3Swizzles};
use rand::Rng;
use shared::players::Player;
use shared::world::giants::{model_point, Giant, GiantPose, QuakeKind};
use shared::world::{
    BlockHitbox, BlockId, BlockTransparency, ChunkMap, MobAction, MobId, MobKind, MobTarget,
    ServerMob,
};

use super::crush::{self, Backlog, SOIL_SIZE};
use super::fight::{self, Act, Around, Dying, FallClip, Fight};
use super::{ground_near, speed, stand, stride, wander, Footfall, Ground, Stride, Walker};
use crate::world::explosion::MOST_POWER;

/// Its feet, beside its centre, and how it wanders.
pub(super) const WALKER: Walker = Walker {
    // one foot then the other, a step (half its stride) apart
    landings: [&[Vec2::new(2.4, 0.0)], &[Vec2::new(-2.4, 0.0)]],
    foot: 1.4,
    knee: 6.0,
    goal: 80.0..=300.0,
    pause_ticks: 60..=240,
    roar_chance: 0.25,
};

// What angers it, and how it picks its attack.

/// A player within this of its centre, along the ground (blocks at its native size), stands at
/// its feet...
const FEET: f32 = 5.0;
/// ...and angers it after this many seconds there.
const FEET_SECONDS: f32 = 3.0;
/// It stomps a prey within this of its centre, along the ground; sweeps one within
/// `SWEEP_REACH`; throws at one within `THROW_REACH` (blocks at its native size, the throw's
/// at most `THROW_MOST`), and walks to one farther.
const STOMP_REACH: f32 = 5.0;
const SWEEP_REACH: f32 = 8.0;
const THROW_REACH: f32 = 40.0;
const THROW_MOST: f32 = 160.0;
/// How far its prey may go before it forgets it, in blocks beyond its reach of a throw.
const FORGET: f32 = 64.0;
/// Seconds it stands between two attacks, at its native tempo.
const REST_SECONDS: f32 = 1.2;
/// How near to facing its prey it turns before it attacks, in radians.
const FACING: f32 = 0.35;

// Its clips, in seconds at its native tempo.

const ROAR: f32 = 2.5;
const STOMP: f32 = 1.58;
const SWEEP: f32 = 1.79;
const THROW: f32 = 2.42;
const FALL: FallClip = FallClip {
    length: 2.5,
    crash: 1.83,
};

// The stomp: its right foot comes down at `SLAM_AT`, where `SLAM_FOOT` is.

const SLAM_AT: f32 = 1.0;
const SLAM_FOOT: Vec3 = Vec3::new(-2.4, 0.0, 0.0);
/// Who the slam hurts and throws: within this share of its size of where its foot came down.
const SLAM_REACH: f32 = 0.5;
/// Its damage at the native size (`fight::damage`), and its throw along the ground and up,
/// blocks a second (`fight::throw_velocity`).
const SLAM_DAMAGE: f32 = 8.0;
const SLAM_THROW: (f32, f32) = (12.0, 14.0);
/// The crater: a ball of this radius, its centre half of it below where the foot came down.
const CRATER: f32 = 3.0;

// The sweep: its right fist goes through these points at these times, in line between them.

const FIST_PATH: [(f32, Vec3); 3] = [
    (0.71, Vec3::new(-5.2, 4.0, 2.5)),
    (0.96, Vec3::new(0.0, 4.0, 4.1)),
    (1.21, Vec3::new(2.9, 4.0, 3.5)),
];
/// The radius of its fist: what it crushes, and how near it strikes a player.
const FIST: f32 = 1.8;
const SWEEP_DAMAGE: f32 = 7.0;
const SWEEP_THROW: (f32, f32) = (22.0, 10.0);

// The throw: its hands dig in at `DIG_AT` at `DIG_HANDS`, tearing a hole of `HOLE` radius
// each; the boulder leaves its hands at `RELEASE_AT`, at `RELEASE`.

const DIG_AT: f32 = 0.58;
const DIG_HANDS: [Vec3; 2] = [Vec3::new(1.1, 0.5, 5.8), Vec3::new(-1.1, 0.5, 5.8)];
const HOLE: f32 = 1.6;
const RELEASE_AT: f32 = 1.79;
const RELEASE: Vec3 = Vec3::new(0.0, 17.0, 2.6);
/// How fast a boulder flies on its way, on average, in blocks a second, and the pull that
/// brings it down, in blocks a second squared.
const BOULDER_SPEED: f32 = 30.0;
const BOULDER_GRAVITY: f32 = 24.0;
/// The shortest and longest flight of a boulder, in seconds.
const BOULDER_FLIGHT: (f32, f32) = (0.8, 4.5);
/// The power of its burst at the native size (`explosion::explode`), grown as the square root
/// of its scale, at most `explosion::MOST_POWER`.
const BOULDER_POWER: f32 = 3.0;
/// The longest a boulder flies before it bursts where it is, in seconds.
const BOULDER_LIFE: f32 = 12.0;
/// The longest step of its flight, in blocks: nothing is passed through.
const BOULDER_STEP: f32 = 0.5;

// Its cairn: a mound along where it lay, from its feet to `LIES` ahead.

const LIES: f32 = 18.2;
/// The half width of its body lying there, and the height its fall sweeps through above it
/// (blocks at the native size): the trees in that box are crushed when it strikes the ground.
const LYING_HALF_WIDTH: f32 = 4.5;
const LYING_HEIGHT: f32 = 11.0;
/// The half width and the height of the cairn at its broadest (blocks at the native size).
const CAIRN_WIDTH: f32 = 3.2;
const CAIRN_HEIGHT: f32 = 2.8;
/// The share of the cells of its heart that are ores; ores of gold from `GOLD_SIZE`, diamonds
/// from `DIAMOND_SIZE`, their shares among the ores.
const ORE_SHARE: f64 = 0.3;
const GOLD_SIZE: f32 = 32.0;
const GOLD_SHARE: f64 = 0.3;
const DIAMOND_SIZE: f32 = 64.0;
const DIAMOND_SHARE: f64 = 0.12;
/// The share of the cells on top that are grassed over: the moss of the old titan.
const MOSS_SHARE: f64 = 0.6;

/// One tick of a titan: dead, it falls; angry, it fights its prey; else it wanders.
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
            Dying::Crashed => {
                let (feet, scale) = (fight::feet(mob), giant.scale(mob.kind));
                let lies = model_point(feet, mob.rotation, scale, Vec3::Z * LIES / 2.0);
                around.quake(lies, giant.size, QuakeKind::Crash);
                // it comes down on the trees where it lies
                let half = Vec3::new(LYING_HALF_WIDTH, LYING_HEIGHT / 2.0, LIES / 2.0);
                let body = crush::Region {
                    centre: model_point(feet, mob.rotation, scale, half.with_x(0.0)),
                    rotation: mob.rotation,
                    half: half * scale,
                };
                around.crush(|chunks, backlog| crush::boxed(chunks, backlog, &body, 0.0));
            }
            Dying::Over => around.deeds.ended.push(id),
        }
        return;
    }
    let kind = mob.kind;
    let scale = giant.scale(kind);
    let tempo = giant.tempo(kind);
    let feet = fight::feet(mob);
    fight.rest = fight.rest.saturating_sub(1);

    // a player at its feet a while angers it
    if matches!(mob.target, MobTarget::None) {
        let at_feet = fight::nearest_prey(around, feet, |player| {
            fight::across(player, feet) <= FEET * scale
                && (player.position.y - mob.position.y).abs() <= giant.size / 2.0 + 2.0
        });
        fight.near = if at_feet.is_some() { fight.near + 1 } else { 0 };
        if let Some(player) = at_feet.filter(|_| fight.near >= fight::ticks(FEET_SECONDS, 1.0)) {
            mob.target = MobTarget::Player(player);
        }
    }

    if let Act::Plays(pose) = fight.act {
        stand(mob, giant, around.chunks, delta);
        let length = attack(mob, giant, fight, around, pose);
        fight.clock += 1;
        if fight.clock >= fight::ticks(length, tempo) {
            fight.act = Act::Calm;
            fight.rest = fight::ticks(REST_SECONDS, tempo);
            giant.take_pose(GiantPose::Idle);
        }
        return;
    }

    let forget = (THROW_REACH * scale).min(THROW_MOST) + FORGET;
    let Some(prey) = fight::prey(mob, fight, around, forget) else {
        wander(mob, giant, around.chunks, delta, rng, &WALKER, footfalls);
        return;
    };
    giant.mind.goal = None;
    giant.mind.wait = 0;
    if !fight.roared {
        fight.roared = true;
        stand(mob, giant, around.chunks, delta);
        fight.begin(Act::Plays(GiantPose::Roar), giant, GiantPose::Roar);
        return;
    }
    let distance = (prey - feet).xz().length();
    if distance > (THROW_REACH * scale).min(THROW_MOST) {
        let speed = speed(kind, giant);
        let went = stride(
            mob,
            giant,
            around.chunks,
            delta,
            &WALKER,
            (prey, speed, GiantPose::Walk),
            footfalls,
        );
        if went != Stride::Went {
            giant.take_pose(GiantPose::Idle);
        }
        return;
    }
    stand(mob, giant, around.chunks, delta);
    let turn = super::turn_step(kind, giant, delta);
    let off = fight::turn_toward(&mut mob.rotation, feet, prey, turn);
    if fight.rest > 0 || off > FACING {
        giant.take_pose(GiantPose::Idle);
        return;
    }
    let pose = if distance <= STOMP_REACH * scale {
        GiantPose::Stomp
    } else if distance <= SWEEP_REACH * scale {
        GiantPose::Sweep
    } else {
        GiantPose::Throw
    };
    fight.begin(Act::Plays(pose), giant, pose);
}

/// What happens at this tick of the attack `pose` (`Fight::clock`). Returns how long the
/// attack's clip lasts, in seconds at the native tempo.
fn attack(
    mob: &ServerMob,
    giant: &mut Giant,
    fight: &mut Fight,
    around: &mut Around,
    pose: GiantPose,
) -> f32 {
    let kind = mob.kind;
    let (scale, tempo, size) = (giant.scale(kind), giant.tempo(kind), giant.size);
    let feet = fight::feet(mob);
    let rotation = mob.rotation;
    let point = |local: Vec3| model_point(feet, rotation, scale, local);
    match pose {
        GiantPose::Stomp => {
            if fight.at(SLAM_AT, tempo) {
                let foot = point(SLAM_FOOT);
                let foot = match ground_near(around.chunks, feet, size, foot) {
                    Ground::At(floor) => foot.with_y(floor as f32),
                    _ => foot,
                };
                slam(around, fight, (kind, scale, size), foot);
            }
            STOMP
        }
        GiantPose::Sweep => {
            let (first, last) = (FIST_PATH[0].0, FIST_PATH[FIST_PATH.len() - 1].0);
            if fight.past(first, tempo) && !fight.past(last, tempo) {
                let fist = point(fist_at(fight.seconds(tempo)));
                let radius = FIST * scale;
                around.crush(|chunks, backlog| crush::ball(chunks, backlog, fist, radius, size));
                let from = feet;
                fight::strike(
                    around,
                    fight,
                    (kind, scale),
                    |player: &Player| fight::within(player, fist, radius + 0.5),
                    (SWEEP_DAMAGE, from, SWEEP_THROW),
                );
            }
            SWEEP
        }
        GiantPose::Throw => {
            if fight.at(DIG_AT, tempo) {
                for hand in DIG_HANDS {
                    let hand = point(hand);
                    let radius = HOLE * scale;
                    // its hands tear the ground out whatever its size: the soil at least
                    let tears = size.max(SOIL_SIZE);
                    around
                        .crush(|chunks, backlog| crush::ball(chunks, backlog, hand, radius, tears));
                    around.quake(hand, size / 2.0, QuakeKind::Step);
                }
            }
            if fight.at(RELEASE_AT, tempo) {
                let target = match mob.target {
                    MobTarget::Player(id) => around
                        .players
                        .get(&id)
                        .map(|player| player.position - Vec3::Y * player.height / 2.0),
                    _ => None,
                };
                if let Some(target) = target {
                    let from = point(RELEASE);
                    around.deeds.boulders.push(boulder(from, target, scale));
                    giant.aim = target;
                }
            }
            THROW
        }
        GiantPose::Roar => ROAR,
        _ => 0.0,
    }
}

/// A titan of `kind`, `scale` and `size` slams its foot down at `foot`: a quake, a crater crushed
/// by its size, and the players near hurt and thrown.
fn slam(
    around: &mut Around,
    fight: &mut Fight,
    (kind, scale, size): (MobKind, f32, f32),
    foot: Vec3,
) {
    around.quake(foot, size, QuakeKind::Slam);
    let crater = CRATER * scale;
    let centre = foot - Vec3::Y * crater / 2.0;
    around.crush(|chunks, backlog| crush::ball(chunks, backlog, centre, crater, size));
    let reach = SLAM_REACH * size;
    fight::strike(
        around,
        fight,
        (kind, scale),
        |player: &Player| fight::within(player, foot, reach),
        (SLAM_DAMAGE, foot, SLAM_THROW),
    );
}

/// Where its fist is `seconds` into a sweep, at its native tempo, in its model's axes: along
/// `FIST_PATH`, in line between its points.
fn fist_at(seconds: f32) -> Vec3 {
    let mut last = FIST_PATH[0];
    for &(time, at) in &FIST_PATH[1..] {
        if seconds <= time {
            let share = ((seconds - last.0) / (time - last.0)).clamp(0.0, 1.0);
            return last.1.lerp(at, share);
        }
        last = (time, at);
    }
    last.1
}

/// A boulder thrown from `from` at `target` by a titan of `scale`: as big as its own grows, on
/// the way that comes down there (`BOULDER_GRAVITY`).
pub(super) fn boulder(from: Vec3, target: Vec3, scale: f32) -> ServerMob {
    let size = MobKind::Boulder.size() * scale;
    let distance = from.distance(target);
    let (shortest, longest) = BOULDER_FLIGHT;
    let time = (distance / BOULDER_SPEED).clamp(shortest, longest);
    let velocity = (target - from) / time + Vec3::Y * BOULDER_GRAVITY * time / 2.0;
    ServerMob {
        width: size.x,
        height: size.y,
        depth: size.z,
        velocity,
        action: MobAction::Walk,
        rotation: Quat::from_rotation_y(velocity.x.atan2(velocity.z)),
        ..ServerMob::new(MobKind::Boulder, from)
    }
}

/// How much bigger than its kind's box a boulder is: its titan's scale.
fn boulder_scale(boulder: &ServerMob) -> f32 {
    boulder.height / MobKind::Boulder.size().y.max(1e-3)
}

/// One tick of a boulder in flight: it falls on, through what any giant goes through (leaves,
/// trees, plants: `crush::is_soft`), crushing it, and bursts on the first other block or player
/// it meets (a blast by its size, an `Impact` quake), or where it is once its time is up.
/// Returns whether it flies on.
pub(super) fn fly_boulder(boulder: &mut ServerMob, around: &mut Around) -> bool {
    let delta = around.delta;
    let radius = boulder.height / 2.0;
    boulder.action_ticks += 1;
    let mut burst = boulder.action_ticks > fight::ticks(BOULDER_LIFE, 1.0);
    if !burst {
        let steps = ((boulder.velocity.length() * delta) / BOULDER_STEP)
            .ceil()
            .max(1.0) as u32;
        let dt = delta / steps as f32;
        for _ in 0..steps {
            boulder.velocity.y -= BOULDER_GRAVITY * dt;
            let next = boulder.position + boulder.velocity * dt;
            let cell = (next - Vec3::Y * radius * 0.5).floor().as_ivec3();
            let chunk = shared::world::global_block_to_chunk_pos(&cell);
            if !around.chunks.is_chunk_loaded(chunk) && !over_the_world(around.chunks, chunk) {
                // gone where the world is not
                return false;
            }
            let meets_block = around.chunks.get_block(cell).is_some_and(|block| {
                block.id.get_visibility() == BlockTransparency::Liquid
                    || (!matches!(block.id.get_hitbox(), BlockHitbox::None)
                        && !crush::is_soft(block.id))
            });
            let meets_player = around.players.values().any(|player| {
                shared::world::hostiles::is_prey(player) && fight::within(player, next, radius)
            });
            boulder.position = next;
            if meets_block || meets_player {
                burst = true;
                break;
            }
        }
    }
    if !burst {
        // the leaves and the trunks it went through
        let at = boulder.position;
        around.crush(|chunks, backlog| crush::ball(chunks, backlog, at, radius, 0.0));
        return true;
    }
    let scale = boulder_scale(boulder);
    let power = (BOULDER_POWER * scale.sqrt()).min(MOST_POWER);
    around.deeds.blasts.push((boulder.position, power));
    let titan = MobKind::Titan.native_size().unwrap_or(16.0);
    around.quake(boulder.position, titan * scale, QuakeKind::Impact);
    false
}

/// How many chunks under a chunk not loaded `over_the_world` looks for one that is.
const SKY_CHUNKS: i32 = 24;

/// Whether the chunk not loaded `chunk` is sky over the world, as the chunks high over the
/// players are never loaded: one is, below it. A boulder flies through it.
fn over_the_world(chunks: &ChunkMap, chunk: IVec3) -> bool {
    (1..=SKY_CHUNKS).any(|down| chunks.is_chunk_loaded(chunk - IVec3::Y * down))
}

/// The cairn of a titan of `size` that fell from `feet`, facing `rotation`: a long mound of
/// stone, cobblestone and gravel where its body lay, from its feet to `LIES` ahead, grassed on
/// top, with ores in its heart (iron; gold from `GOLD_SIZE`, diamonds from `DIAMOND_SIZE`),
/// queued as any change of a giant (`Backlog::place`): it fills only what is empty or soft.
pub(super) fn cairn(
    chunks: &ChunkMap,
    backlog: &mut Backlog,
    (feet, rotation): (Vec3, Quat),
    size: f32,
    rng: &mut impl Rng,
) {
    let scale = size / MobKind::Titan.native_size().unwrap_or(16.0);
    let forward = (rotation * Vec3::Z).xz().normalize_or(Vec2::Y);
    let left = Vec2::new(forward.y, -forward.x);
    let (length, width, height) = (LIES * scale, CAIRN_WIDTH * scale, CAIRN_HEIGHT * scale);
    let ends = [feet.xz(), feet.xz() + forward * length];
    let low = ends[0].min(ends[1]) - Vec2::splat(width + 1.0);
    let high = ends[0].max(ends[1]) + Vec2::splat(width + 1.0);
    for x in low.x.floor() as i32..=high.x.ceil() as i32 {
        for z in low.y.floor() as i32..=high.y.ceil() as i32 {
            let column = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
            let off = column - feet.xz();
            let along = off.dot(forward) / length;
            if !(0.0..=1.0).contains(&along) {
                continue;
            }
            // broadest about its chest, thinning to its head and its feet
            let profile = (std::f32::consts::PI * along).sin().max(0.0).powf(0.6);
            let half = width * profile;
            let side = off.dot(left).abs();
            if side >= half {
                continue;
            }
            let tall = height * profile * (1.0 - (side / half).powi(2)).sqrt();
            let cells = tall.round() as i32;
            if cells <= 0 {
                continue;
            }
            let floor = match ground_near(chunks, feet, size, Vec3::new(column.x, 0.0, column.y)) {
                Ground::At(floor) => floor,
                _ => continue,
            };
            for up in 0..cells {
                let cell = IVec3::new(x, floor + up, z);
                let heart = (side / half).powi(2) + ((up as f32 + 0.5) / tall).powi(2) < 0.3;
                let block = if heart && rng.gen_bool(ORE_SHARE) {
                    ore(size, rng)
                } else if up == cells - 1 && rng.gen_bool(MOSS_SHARE) {
                    BlockId::Grass
                } else if up == 0 && rng.gen_bool(0.4) {
                    BlockId::Gravel
                } else if heart || rng.gen_bool(0.4) {
                    BlockId::Stone
                } else {
                    BlockId::Cobblestone
                };
                backlog.place(cell, block);
            }
        }
    }
}

/// An ore of the heart of the cairn of a titan of `size`.
fn ore(size: f32, rng: &mut impl Rng) -> BlockId {
    if size >= DIAMOND_SIZE && rng.gen_bool(DIAMOND_SHARE) {
        BlockId::DiamondOre
    } else if size >= GOLD_SIZE && rng.gen_bool(GOLD_SHARE) {
        BlockId::GoldOre
    } else {
        BlockId::IronOre
    }
}
