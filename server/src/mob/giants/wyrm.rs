//! The Ember Wyrm: a flyer that circles its home high over the ground. Hostile: it sees a player
//! within its hunting range, roars, and makes **strafing runs**: it dives to fly low past its
//! prey, and as it passes **breathes** fire along `Giant::aim` (rays from its mouth in a cone:
//! the cells they meet catch fire, the players in it burn and are hurt), then climbs and turns
//! for the next run. Now and then it **lands** on high ground near its prey (a quake, a gust
//! that throws the players near), **bites**, roars, and takes off. Under half its health it
//! climbs shorter between its runs. Dead, it falls out of the sky and craters where it strikes.
//!
//! Its numbers, at its native size (a wingspan of 20 blocks: `mobs.ron`), are a first guess for
//! the play test, all here. The times and points of its clips are those of `EmberWyrm.glb`
//! (`tools/assetgen/giants/wyrm.py`); points are in its model's axes (`left`, `up`, `forward`:
//! `giants::model_point`).

use std::f32::consts::TAU;

use bevy::math::{IVec3, Quat, Vec2, Vec3, Vec3Swizzles};
use rand::Rng;
use shared::players::fire::BURNING_TICKS;
use shared::players::game_mode::{DamageSource, THROWN_OFF_TICKS};
use shared::players::Player;
use shared::world::fire::flammability;
use shared::world::giants::{model_point, Giant, GiantBlow, GiantPose, QuakeKind, WYRM_MOUTH};
use shared::world::hostiles::{is_prey, line_of_sight};
use shared::world::{
    global_block_to_chunk_pos, world_position_to_chunk_position, BlockHitbox, BlockTransparency,
    ChunkMap, MobId, MobTarget, ServerMob,
};

use super::fight::{self, Act, Around, Fight, LINGER_SECONDS};
use super::{crush, flies_through, ground, speed, wrap, yaw_of, Ground};
use crate::world::explosion::MOST_POWER;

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
/// How fast it turns in a fight, in radians a second at its native size: a bigger one wider.
const TURN: f32 = 1.4;
/// How far above the ground its body keeps at the least, in blocks.
const CLEARANCE: f32 = 1.0;

// Its hunt.

/// It sees a player within this many blocks along the ground, and twice its size, at any
/// height; it forgets one `FORGET` blocks farther.
const SIGHT: f32 = 64.0;
const FORGET: f32 = 64.0;

// Its runs.

/// How high above its prey its feet pass, in blocks at its native size.
const RUN_ABOVE: f32 = 4.0;
/// How fast it flies a run, as a share of its flight's speed.
const RUN_SPEED: f32 = 1.3;
/// The longest run, and the longest breath, in seconds.
const RUN_SECONDS: f32 = 12.0;
const BREATH_SECONDS: f32 = 3.0;
/// It opens its mouth once its prey is within this of its mouth along the ground (blocks at its
/// native size) and ahead of it.
const BREATH_START: f32 = 22.0;
/// How far its breath goes (blocks at its native size), how wide its cone is (radians off its
/// aim), and how many rays it casts a tick.
const BREATH_REACH: f32 = 26.0;
const BREATH_CONE: f32 = 0.3;
const BREATH_RAYS: u32 = 8;
/// How far down from its front it may aim, in radians: past it, the prey is behind and the
/// breath ends.
const BREATH_TURN: f32 = 1.3;
/// The damage of its breath at its native size (`fight::damage`), each time a player in its
/// cone may be hurt again.
const BREATH_DAMAGE: f32 = 3.0;
/// How long it climbs after a run before it turns for the next, in seconds; shorter under half
/// its health.
const CLIMB_SECONDS: f32 = 4.0;
const CLIMB_SECONDS_HURT: f32 = 2.0;
/// The runs it makes before it lands.
const RUNS_PER_LANDING: u32 = 3;

// Its landing, at its clip's times (`Land` 1.21 s): it starts `LAND_LIFT` above standing
// height and its hind feet touch at `TOUCH_AT`.

const LAND: f32 = 1.21;
const LAND_LIFT: f32 = 1.4;
const TOUCH_AT: f32 = 0.5;
/// It lands on the highest of a few spots within this share of its size of its prey.
const LAND_AROUND: f32 = 1.0;
const LAND_TRIES: u32 = 8;
/// The longest it flies to land before it gives up and runs again, in seconds.
const LANDING_SECONDS: f32 = 15.0;
/// The gust of its landing throws the players within this share of its size, along the ground
/// and up, blocks a second.
const GUST: f32 = 1.2;
const GUST_THROW: (f32, f32) = (14.0, 8.0);

// On the ground: a bite at `JAWS_AT` (`Bite` 0.92 s) where its jaws shut, a roar.

const BITE: f32 = 0.92;
const JAWS_AT: f32 = 0.54;
const JAWS: Vec3 = Vec3::new(0.0, 1.6, 9.0);
/// How near the jaws a player is bitten, in blocks at its native size; the bite's damage and
/// throw.
const BITE_REACH: f32 = 2.5;
const BITE_DAMAGE: f32 = 9.0;
const BITE_THROW: (f32, f32) = (8.0, 5.0);
const ROAR: f32 = 2.5;

// Its fall: its clip strikes the ground at `FALL_CRASH` (`Fall` 2.5 s); falling from the sky it
// is pulled down so as to strike it then, within `FALL_PULL`.

const FALL_LENGTH: f32 = 2.5;
const FALL_CRASH: f32 = 1.42;
const FALL_PULL: (f32, f32) = (8.0, 120.0);
/// The power of the blast where it strikes the ground at its native size, grown as the square
/// root of its scale, at most `explosion::MOST_POWER`.
const CRASH_POWER: f32 = 3.0;
/// The longest it falls into a chasm with no bottom before it is gone, in seconds.
const FALL_MOST_SECONDS: f32 = 10.0;
/// The room it takes on the ground, landed or fallen, at its native size (sideways, up, forward
/// from its feet): a box about this centre, of this half size, from its tail to its nose, its
/// wings spread beside it, and up through the crowns of the trees it comes down through.
const ROOM_CENTRE: Vec3 = Vec3::new(0.0, 6.0, -0.5);
const ROOM_HALF: Vec3 = Vec3::new(8.0, 6.0, 9.5);

/// One tick of a wyrm: dead, it falls; hunting, it runs at its prey, lands and bites; else it
/// circles its home.
pub(super) fn step(
    id: MobId,
    mob: &mut ServerMob,
    giant: &mut Giant,
    fight: &mut Fight,
    around: &mut Around,
    rng: &mut impl Rng,
) {
    if mob.damage >= mob.max_health() {
        fall(id, mob, giant, fight, around);
        return;
    }
    let kind = mob.kind;
    let (scale, tempo, size) = (giant.scale(kind), giant.tempo(kind), giant.size);
    let delta = around.delta;
    let feet = fight::feet(mob);

    // a player within its sight below it is its prey
    if matches!(mob.target, MobTarget::None) {
        let sight = SIGHT + 2.0 * size;
        if let Some(player) =
            fight::nearest_prey(around, feet, |player| fight::across(player, feet) <= sight)
        {
            mob.target = MobTarget::Player(player);
            fight.roared = false;
        }
    }
    let forget = SIGHT + 2.0 * size + FORGET;
    let prey = match fight.act {
        // a pose plays out before the prey is looked at again
        Act::Plays(_) => match mob.target {
            MobTarget::Player(id) => around.players.get(&id).map(|player| player.position),
            _ => None,
        },
        _ => fight::prey(mob, fight, around, forget),
    };
    let Some(prey) = prey else {
        if fight.grounded {
            fight.grounded = false;
        }
        if let Act::Plays(_) = fight.act {
            fight.calm(mob);
        }
        circle(mob, giant, around.chunks, delta);
        return;
    };
    let hurt = mob.damage * 2 >= mob.max_health();
    let flight = speed(kind, giant);
    match fight.act {
        Act::Calm => {
            // it roars where it flies, then runs
            hover(mob, giant);
            if fight.roared {
                fight.begin(Act::Run, giant, GiantPose::Fly);
            } else {
                fight.roared = true;
                fight.begin(Act::Plays(GiantPose::Roar), giant, GiantPose::Roar);
            }
        }
        Act::Plays(pose) => {
            let length = match pose {
                GiantPose::Land => land(mob, giant, fight, around),
                GiantPose::Bite => {
                    if fight.at(JAWS_AT, tempo) {
                        let jaws = model_point(feet, mob.rotation, scale, JAWS);
                        let reach = BITE_REACH * scale;
                        fight::strike(
                            around,
                            fight,
                            (kind, scale, GiantBlow::Bite),
                            |player: &Player| fight::within(player, jaws, reach),
                            (BITE_DAMAGE, feet, BITE_THROW),
                        );
                    }
                    BITE
                }
                _ => ROAR,
            };
            if !fight.grounded && pose != GiantPose::Land {
                hover(mob, giant);
            } else {
                mob.velocity = Vec3::ZERO;
            }
            fight.clock += 1;
            if fight.past(length, tempo) {
                if fight.grounded {
                    // after its landing, it bites; after its bite, it roars; then it takes off
                    if pose != GiantPose::Land {
                        fight.stage += 1;
                    }
                    fight.begin(Act::Grounded, giant, GiantPose::Idle);
                } else {
                    fight.begin(Act::Run, giant, GiantPose::Fly);
                }
            }
        }
        Act::Run => {
            fight.clock += 1;
            let low = prey + Vec3::Y * (RUN_ABOVE * scale + mob.height / 2.0);
            let breathing = giant.pose == GiantPose::Breath;
            let turn = if breathing { TURN / 2.0 } else { TURN };
            fly_to(
                mob,
                giant,
                around.chunks,
                (low, flight * RUN_SPEED, turn),
                delta,
            );
            let feet = fight::feet(mob);
            let mouth = model_point(feet, mob.rotation, scale, WYRM_MOUTH);
            let forward = mob.rotation * Vec3::Z;
            let toward = (prey - mouth).with_y(0.0);
            let ahead = toward.normalize_or_zero().dot(forward);
            if !breathing && toward.length() <= BREATH_START * scale && ahead > 0.5 {
                giant.take_pose(GiantPose::Breath);
                fight.stage = fight.clock;
            }
            let done = if giant.pose == GiantPose::Breath {
                let over = fight.clock - fight.stage > fight::ticks(BREATH_SECONDS, tempo);
                over || !breathe(mob, giant, around, (prey, mouth), rng)
            } else {
                fight.past(RUN_SECONDS, 1.0)
            };
            if done {
                fight.runs += 1;
                giant.aim = Vec3::ZERO;
                fight.begin(Act::Climb, giant, GiantPose::Fly);
            }
        }
        Act::Climb => {
            fight.clock += 1;
            let forward = mob.rotation * Vec3::Z;
            let cruise = cruise_height(mob, giant, around.chunks).unwrap_or(mob.position.y);
            let ahead = (mob.position + forward * flight * 4.0).with_y(cruise);
            fly_to(mob, giant, around.chunks, (ahead, flight, TURN), delta);
            let climb = if hurt {
                CLIMB_SECONDS_HURT
            } else {
                CLIMB_SECONDS
            };
            if fight.past(climb, 1.0) {
                if fight.runs >= RUNS_PER_LANDING {
                    fight.target = Some(land_spot(around.chunks, prey, size * LAND_AROUND, rng));
                    fight.begin(Act::Landing, giant, GiantPose::Fly);
                } else {
                    fight.begin(Act::Run, giant, GiantPose::Fly);
                }
            }
        }
        Act::Landing => {
            fight.clock += 1;
            let Some(spot) = fight.target else {
                fight.begin(Act::Run, giant, GiantPose::Fly);
                return;
            };
            let above = spot + Vec3::Y * (mob.height / 2.0 + LAND_LIFT * scale);
            fly_to(mob, giant, around.chunks, (above, flight, TURN), delta);
            let near = (mob.position - above).xz().length() <= (flight * delta * 2.0).max(2.0);
            if near && (mob.position.y - above.y).abs() <= 2.0 {
                mob.position = above;
                fight.stage = 0;
                fight.begin(Act::Plays(GiantPose::Land), giant, GiantPose::Land);
            } else if fight.past(LANDING_SECONDS, 1.0) {
                fight.begin(Act::Run, giant, GiantPose::Fly);
            }
        }
        Act::Grounded => {
            mob.velocity = Vec3::ZERO;
            giant.mind.speed = 0.0;
            let turn = TURN / scale.max(0.01).sqrt() * delta;
            let off = fight::turn_toward(&mut mob.rotation, feet, prey, turn);
            let jaws = model_point(feet, mob.rotation, scale, JAWS);
            let in_reach = around
                .players
                .values()
                .any(|player| is_prey(player) && fight::within(player, jaws, BITE_REACH * scale));
            match fight.stage {
                0 if in_reach && off < 0.4 => {
                    fight.begin(Act::Plays(GiantPose::Bite), giant, GiantPose::Bite)
                }
                0 => fight.stage = 1,
                1 => fight.begin(Act::Plays(GiantPose::Roar), giant, GiantPose::Roar),
                _ => {
                    // it takes off
                    fight.grounded = false;
                    fight.runs = 0;
                    fight.begin(Act::Climb, giant, GiantPose::Fly);
                }
            }
        }
        Act::Charge | Act::Stunned | Act::Dying => fight.act = Act::Calm,
    }
}

/// It stays where it is in the air.
fn hover(mob: &mut ServerMob, giant: &mut Giant) {
    mob.velocity = Vec3::ZERO;
    giant.mind.speed = 0.0;
}

/// The height its centre cruises at over the ground under it: `HEIGHT` and its size above it;
/// none over a chasm deeper than it looks, or chunks not loaded.
fn cruise_height(mob: &ServerMob, giant: &Giant, chunks: &ChunkMap) -> Option<f32> {
    let top = mob.position.y.ceil() as i32 + 1;
    let bottom = top - GROUND_DEPTH;
    match ground(chunks, mob.position.xz(), (top, bottom), bottom - 1) {
        Ground::At(floor) => {
            Some(floor as f32 + HEIGHT + giant.size * HEIGHT_PER_SIZE + mob.height / 2.0)
        }
        _ => None,
    }
}

/// One tick of flight toward `to` at `speed` blocks a second: it turns at `turn` radians a
/// second at its native size (slower the bigger), flies on along its way, climbs or sinks toward
/// `to` at `CLIMB` of its speed, and keeps its body `CLEARANCE` over the ground. It flies on
/// through the sky the server does not load over the world (`flies_through`); before the columns
/// not loaded it turns where it is, toward `to`, until its way goes on through the world held.
fn fly_to(
    mob: &mut ServerMob,
    giant: &mut Giant,
    chunks: &ChunkMap,
    (to, speed, turn): (Vec3, f32, f32),
    delta: f32,
) {
    let centre = mob.position;
    let way = (to - centre).xz();
    let yaw = yaw_of(mob.rotation);
    let off = if way.length_squared() > 1e-6 {
        wrap(way.x.atan2(way.y) - yaw)
    } else {
        0.0
    };
    let most = turn / giant.scale(mob.kind).max(0.01).sqrt() * delta;
    let yaw = yaw + off.clamp(-most, most);
    let forward = Vec3::new(yaw.sin(), 0.0, yaw.cos());
    let mut next = centre + forward * (speed * delta).min(way.length().max(speed * delta * 0.25));
    if !flies_through(chunks, world_position_to_chunk_position(next)) {
        // at the edge of the world held, it turns where it is
        mob.rotation = Quat::from_rotation_y(yaw);
        hover(mob, giant);
        return;
    }
    let rise = speed * CLIMB * delta;
    next.y = centre.y + (to.y - centre.y).clamp(-rise, rise);
    let top = centre.y.ceil() as i32 + 1;
    let bottom = top - GROUND_DEPTH;
    if let Ground::At(floor) = ground(chunks, next.xz(), (top, bottom), bottom - 1) {
        next.y = next.y.max(floor as f32 + mob.height / 2.0 + CLEARANCE);
    }
    mob.rotation = Quat::from_rotation_y(yaw);
    mob.velocity = (next - centre) / delta;
    mob.position = next;
    giant.mind.speed = speed;
}

/// One tick of its breath at `prey`, from its `mouth`: it aims at its prey (`Giant::aim`) while
/// its prey is not behind it; rays from its mouth in a cone about its aim set the cells they
/// meet alight (`crush::Backlog::ignite`, where the giants may break the world), and the players
/// in the cone burn and are hurt. Returns whether it breathes on.
fn breathe(
    mob: &ServerMob,
    giant: &mut Giant,
    around: &mut Around,
    (prey, mouth): (Vec3, Vec3),
    rng: &mut impl Rng,
) -> bool {
    let kind = mob.kind;
    let scale = giant.scale(kind);
    let forward = mob.rotation * Vec3::Z;
    let aim = (prey - mouth).normalize_or(forward);
    if aim.angle_between(forward) > BREATH_TURN || aim.with_y(0.0).dot(forward) < 0.0 {
        return false;
    }
    giant.aim = aim;
    let reach = BREATH_REACH * scale;
    let spread = BREATH_CONE.tan();
    for _ in 0..BREATH_RAYS {
        let jitter = Vec3::new(
            rng.gen_range(-1.0..1.0),
            rng.gen_range(-1.0..1.0),
            rng.gen_range(-1.0..1.0),
        ) * spread;
        let ray = (aim + jitter).normalize_or(aim);
        if let Some(cell) = alight(around.chunks, mouth, ray, reach) {
            around.crush(|_, backlog| backlog.ignite(cell));
        }
    }
    let points = fight::damage(BREATH_DAMAGE, scale, around.difficulty);
    for player in around.players.values_mut() {
        if !is_prey(player) {
            continue;
        }
        let to = player.position - mouth;
        let distance = to.length();
        // the cone, widened by the player's own size
        let cone = BREATH_CONE + (1.0 / distance.max(1.0)).atan();
        if distance > reach || to.angle_between(aim) > cone {
            continue;
        }
        if !line_of_sight(around.chunks, mouth, player.position) {
            continue;
        }
        player.burning_ticks = player.burning_ticks.max(BURNING_TICKS);
        player.hurt(points, DamageSource::Giant(kind, GiantBlow::Breath));
    }
    true
}

/// The cell a ray of breath from `from` along `ray` sets alight within `reach`: the empty cell
/// before the first block it meets, or a plant that burns it meets; none when it meets a
/// liquid, chunks not loaded, or nothing.
fn alight(chunks: &ChunkMap, from: Vec3, ray: Vec3, reach: f32) -> Option<IVec3> {
    const STEP: f32 = 0.5;
    let mut before = None;
    let steps = (reach / STEP).ceil() as u32;
    for i in 0..=steps {
        let at = from + ray * (i as f32 * STEP);
        let cell = at.floor().as_ivec3();
        if Some(cell) == before {
            continue;
        }
        if !chunks.is_chunk_loaded(global_block_to_chunk_pos(&cell)) {
            return None;
        }
        let Some(block) = chunks.get_block(cell) else {
            before = Some(cell);
            continue;
        };
        if block.id.get_visibility() == BlockTransparency::Liquid {
            return None;
        }
        if matches!(block.id.get_hitbox(), BlockHitbox::None) {
            if flammability(block.id).is_some() {
                return Some(cell);
            }
            before = Some(cell);
            continue;
        }
        return before;
    }
    None
}

/// The spot it lands on: the highest ground of a few spots within `radius` of `prey`, its
/// prey's own when none is found.
fn land_spot(chunks: &ChunkMap, prey: Vec3, radius: f32, rng: &mut impl Rng) -> Vec3 {
    let top = (prey.y + radius).ceil() as i32;
    let bottom = (prey.y - radius).floor() as i32;
    let mut best: Option<Vec3> = None;
    for _ in 0..LAND_TRIES {
        let spot = fight::around_point(prey, radius, rng);
        if let Ground::At(floor) = ground(chunks, spot.xz(), (top, bottom), bottom - 1) {
            let spot = spot.with_y(floor as f32);
            if best.is_none_or(|best| spot.y > best.y) {
                best = Some(spot);
            }
        }
    }
    best.unwrap_or_else(
        || match ground(chunks, prey.xz(), (top, bottom), bottom - 1) {
            Ground::At(floor) => prey.with_y(floor as f32),
            _ => prey,
        },
    )
}

/// One tick of its landing (`GiantPose::Land`): it comes down from `LAND_LIFT` above standing
/// height onto its spot until its hind feet touch at `TOUCH_AT`, when the ground shakes and the
/// gust of its wings throws the players near. Returns the length of its clip.
fn land(mob: &mut ServerMob, giant: &mut Giant, fight: &mut Fight, around: &mut Around) -> f32 {
    let kind = mob.kind;
    let (scale, tempo, size) = (giant.scale(kind), giant.tempo(kind), giant.size);
    let Some(spot) = fight.target else {
        return LAND;
    };
    let touch = fight::ticks(TOUCH_AT, tempo).max(1);
    let standing = spot + Vec3::Y * mob.height / 2.0;
    if fight.clock < touch {
        let lift = LAND_LIFT * scale * (1.0 - (fight.clock + 1) as f32 / touch as f32);
        mob.position = standing + Vec3::Y * lift;
    }
    if fight.clock + 1 == touch {
        fight.grounded = true;
        around.quake(spot, size * 0.8, QuakeKind::Land);
        // it comes down on the trees where it lands
        let room = room(spot, mob.rotation, scale);
        around.crush(|chunks, backlog| crush::boxed(chunks, backlog, &room, 0.0));
        let reach = GUST * size;
        for player in around.players.values_mut() {
            if is_prey(player) && fight::across(player, spot) <= reach {
                player.launch(fight::throw_velocity(
                    spot,
                    player.position,
                    GUST_THROW,
                    scale,
                ));
                // a fall it throws a player into is the wyrm's
                player.last_mob_hit = Some((kind, THROWN_OFF_TICKS));
            }
        }
    }
    LAND
}

/// One tick of a wyrm dead: it begins its fall (`GiantPose::Fall`); from the sky it is pulled
/// down so as to strike the ground as its clip does, drifting on; where it strikes, the ground
/// craters (a blast) and shakes. It lies until `LINGER_SECONDS` after its clip.
fn fall(id: MobId, mob: &mut ServerMob, giant: &mut Giant, fight: &mut Fight, around: &mut Around) {
    let tempo = giant.tempo(mob.kind);
    let delta = around.delta;
    let feet = fight::feet(mob);
    let top = mob.position.y.ceil() as i32 + 1;
    let bottom = top - GROUND_DEPTH;
    let floor = match ground(around.chunks, feet.xz(), (top, bottom), bottom - 1) {
        Ground::At(floor) => Some(floor as f32),
        _ => None,
    };
    if fight.act != Act::Dying {
        let drift = giant.mind.speed;
        fight.begin(Act::Dying, giant, GiantPose::Fall);
        fight.stage = 0;
        giant.mind.speed = drift;
        giant.aim = Vec3::ZERO;
        let height = floor.map_or(0.0, |floor| feet.y - floor);
        let time = FALL_CRASH * tempo;
        let pull = (2.0 * height / (time * time)).clamp(FALL_PULL.0, FALL_PULL.1);
        fight.fall = (0.0, pull);
        fight.grounded = height <= 0.5;
        mob.velocity = Vec3::ZERO;
        return;
    }
    fight.clock += 1;
    if fight.grounded {
        mob.velocity = Vec3::ZERO;
        giant.mind.speed = 0.0;
        // it died standing: its clip strikes the ground
        if fight.at(FALL_CRASH, tempo) && fight.stage == 0 {
            crash(mob, giant, fight, around, feet);
        }
    } else {
        let (speed, pull) = fight.fall;
        let speed = speed + pull * delta;
        fight.fall.0 = speed;
        let forward = mob.rotation * Vec3::Z;
        giant.mind.speed *= 0.97;
        let mut next = feet + forward * giant.mind.speed * delta - Vec3::Y * speed * delta;
        let landed = floor.is_some_and(|floor| next.y <= floor);
        if let Some(floor) = floor.filter(|_| landed) {
            next.y = floor;
        }
        mob.velocity = (next - feet) / delta;
        mob.position = next + Vec3::Y * mob.height / 2.0;
        if landed {
            fight.grounded = true;
            mob.velocity = Vec3::ZERO;
            crash(mob, giant, fight, around, next);
        } else if fight.past(FALL_MOST_SECONDS, 1.0) {
            around.deeds.ended.push(id);
            return;
        }
    }
    let over = fight::ticks(FALL_LENGTH, tempo) + fight::ticks(LINGER_SECONDS, 1.0);
    if fight.grounded && fight.stage > 0 && fight.clock >= over {
        around.deeds.ended.push(id);
    }
}

/// It strikes the ground at `feet`: a crater, a quake, and the trees where it lies are crushed.
fn crash(mob: &ServerMob, giant: &Giant, fight: &mut Fight, around: &mut Around, feet: Vec3) {
    let scale = giant.scale(mob.kind);
    fight.stage = 1;
    // its fall's clock goes on from its clip's strike
    fight.clock = fight
        .clock
        .max(fight::ticks(FALL_CRASH, giant.tempo(mob.kind)));
    around.quake(feet, giant.size, QuakeKind::Crash);
    let power = (CRASH_POWER * scale.sqrt()).min(MOST_POWER);
    let blow = DamageSource::Giant(mob.kind, GiantBlow::Crash);
    around.deeds.blasts.push((feet, power, blow));
    let room = room(feet, mob.rotation, scale);
    around.crush(|chunks, backlog| crush::boxed(chunks, backlog, &room, 0.0));
}

/// The room it takes on the ground (`ROOM_HALF`), its feet at `feet`, facing as `rotation`.
fn room(feet: Vec3, rotation: Quat, scale: f32) -> crush::Region {
    crush::Region {
        centre: model_point(feet, rotation, scale, ROOM_CENTRE),
        rotation,
        half: ROOM_HALF * scale,
    }
}

/// One tick of a wyrm at peace: it flies on its circle about its home, at its height over the
/// ground; over a chasm deeper than it looks it keeps its height, and over the columns not loaded
/// (`flies_through`) it hovers.
fn circle(mob: &mut ServerMob, giant: &mut Giant, chunks: &ChunkMap, delta: f32) {
    giant.take_pose(GiantPose::Fly);
    giant.aim = Vec3::ZERO;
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
    let target = home.xz() + Vec2::new(aim.cos(), aim.sin()) * radius;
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
        _ if flies_through(chunks, world_position_to_chunk_position(next)) => centre.y,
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
    if way != Vec2::ZERO {
        mob.rotation = Quat::from_rotation_y(way.x.atan2(way.y));
    }
    giant.mind.angle = giant.mind.angle.rem_euclid(TAU);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::Transform;
    use rand::{rngs::StdRng, SeedableRng};
    use shared::players::game_mode::MAX_HEALTH;
    use shared::world::hostiles::Difficulty;
    use shared::world::{BlockData, BlockDirection, BlockId, MobKind};

    use crate::mob::giants::crush::Backlog;
    use crate::mob::giants::fight::Deeds;

    /// A wyrm hovering at the origin facing +x, a player before its mouth, and behind the player
    /// a wall of logs (z below 0) and leaves (z from 0), on a stone floor.
    fn scene() -> (ChunkMap, ServerMob, Player, i32) {
        let mut chunks = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(63));
        let block = |id| BlockData::new(id, BlockDirection::Front);
        for x in -16..48 {
            for z in -16..16 {
                chunks.set_block(IVec3::new(x, 0, z), block(BlockId::Stone));
            }
        }
        let wall = 24;
        for y in 1..24 {
            for z in -12..12 {
                let id = if z < 0 {
                    BlockId::OakLog
                } else {
                    BlockId::OakLeaves
                };
                chunks.set_block(IVec3::new(wall, y, z), block(id));
            }
        }
        let mut wyrm = ServerMob::new_giant(MobKind::EmberWyrm, Vec3::new(0.5, 10.0, 0.5), 20.0);
        wyrm.rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let at = Vec3::new(16.5, 10.9, 0.5);
        let mut player = Player::new(1, "p1".into(), at, Transform::default());
        player.position = at;
        (chunks, wyrm, player, wall)
    }

    /// Its breath at the player for a second, the giants allowed to break the world or not;
    /// the fires it lit, once the backlog ran, and the player.
    fn breath(breaking: bool) -> (Vec<IVec3>, Player, i32) {
        let (mut chunks, wyrm, player, wall) = scene();
        let mut giant = wyrm.giant.clone().unwrap();
        let prey = player.position;
        let mut players = [(1, player)].into_iter().collect();
        let mut backlog = Backlog::default();
        let mut deeds = Deeds::default();
        let rng = &mut StdRng::seed_from_u64(7);
        let scale = giant.scale(wyrm.kind);
        let mouth = model_point(fight::feet(&wyrm), wyrm.rotation, scale, WYRM_MOUTH);
        for _ in 0..shared::WORLD_TICKS_PER_SECOND {
            let mut around = Around {
                chunks: &chunks,
                players: &mut players,
                backlog: &mut backlog,
                breaking,
                difficulty: Difficulty::Normal,
                deeds: &mut deeds,
                delta: shared::WORLD_TICK_SECS,
            };
            assert!(breathe(&wyrm, &mut giant, &mut around, (prey, mouth), rng));
        }
        assert!(giant.aim.x > 0.9, "it aims at its prey: {}", giant.aim);
        while !backlog.is_empty() {
            backlog.run(&mut chunks, |_| false, |_| false);
        }
        let mut fires = Vec::new();
        for x in -16..48 {
            for y in 0..32 {
                for z in -16..16 {
                    let cell = IVec3::new(x, y, z);
                    if chunks
                        .get_block(cell)
                        .is_some_and(|b| b.id == BlockId::Fire)
                    {
                        fires.push(cell);
                    }
                }
            }
        }
        (fires, players.remove(&1).unwrap(), wall)
    }

    #[test]
    fn the_breath_sets_wood_and_leaves_alight_and_burns_the_player_in_its_cone() {
        let (fires, player, wall) = breath(true);
        assert!(
            fires.iter().all(|fire| fire.x < wall),
            "on the near side of the wall"
        );
        assert!(
            fires.iter().any(|fire| fire.x == wall - 1 && fire.z < 0),
            "by the logs"
        );
        assert!(
            fires.iter().any(|fire| fire.x == wall - 1 && fire.z >= 0),
            "by the leaves"
        );
        assert!(player.is_burning());
        assert!(player.health < MAX_HEALTH);
    }

    #[test]
    fn with_giant_breaking_off_the_breath_lights_nothing_but_still_burns_the_player() {
        let (fires, player, _) = breath(false);
        assert!(fires.is_empty(), "{fires:?}");
        assert!(player.is_burning());
        assert!(player.health < MAX_HEALTH);
    }

    #[test]
    fn the_breath_ends_once_its_prey_is_behind_it() {
        let (chunks, wyrm, player, _) = scene();
        let mut giant = wyrm.giant.clone().unwrap();
        let behind = Vec3::new(-30.0, 10.0, 0.5);
        let mut players = [(1, player)].into_iter().collect();
        let (mut backlog, mut deeds) = (Backlog::default(), Deeds::default());
        let mut around = Around {
            chunks: &chunks,
            players: &mut players,
            backlog: &mut backlog,
            breaking: true,
            difficulty: Difficulty::Normal,
            deeds: &mut deeds,
            delta: shared::WORLD_TICK_SECS,
        };
        let mouth = model_point(fight::feet(&wyrm), wyrm.rotation, 1.0, WYRM_MOUTH);
        let rng = &mut StdRng::seed_from_u64(7);
        assert!(!breathe(
            &wyrm,
            &mut giant,
            &mut around,
            (behind, mouth),
            rng
        ));
    }
}
