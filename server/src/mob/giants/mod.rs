//! The giants (`docs/rfcs/giants.md`): the Cairn Titan, the Ember Wyrm and the Stone Behemoth,
//! mobs of 8 to 128 blocks (`shared::world::giants::Giant`). None of the mobs' physics moves
//! them (`behavior::step_mobs`, `push_mobs`, `fit_boxes_system` skip them): their own system
//! walks them on the ground, or flies them, kinematically (`giants_system`).
//!
//! A walker's feet follow the ground under its centre (`ground`), eased: it never pops up a
//! cliff in one tick, stops over a column not loaded, and turns away from a rise of more than
//! half its size, or a drop of more than its size, within its next stride. Its gait is a phase
//! that goes on with the ground it covers: at each half of its walk cycle a foot lands (a pair
//! for the behemoth), crushing what it comes down on (`crush`) and shaking the ground for the
//! players around (`Quake`, sent by `broadcast_quakes_system`).
//!
//! Each family fights in its own way (`titan`, `wyrm`, `behemoth`, what they share in `fight`):
//! a titan angered stomps, sweeps and throws boulders (`MobKind::Boulder`, flown here), a wyrm
//! hunts and breathes fire, a behemoth charges. Dead, a giant falls, lies a while, and leaves
//! its spoils (a titan its cairn too). While one fights, the players near see its bar
//! (`tell`).
//!
//! A giant is seen from far (`view_distance`), and is awake as long as a player sees it
//! (`mob::sleep`).

mod behemoth;
pub mod crush;
mod fight;
mod titan;
mod wyrm;

use std::f32::consts::{PI, TAU};
use std::ops::RangeInclusive;

use bevy::math::{EulerRot, IVec3, Quat, Vec2, Vec3, Vec3Swizzles};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use shared::features::FeatureCodec;
use shared::messages::{BossBar, PlayerId, ServerToClientMessage};
use shared::world::giants::{self, Giant, GiantPose, Quake, QuakeKind};
use shared::world::{
    global_block_to_chunk_pos, ChunkMap, MobAction, MobId, MobKind, MobTarget, ServerMob,
    WorldRules,
};
use shared::CHUNK_SIZE;

use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world::explosion::{explode, Blast};
use fight::{Around, Deeds, Fight};

/// The farthest a giant is seen, and keeps awake, in chunks (`view_distance`).
pub const GIANT_VIEW_MAX: i32 = 48;
/// How far from a giant that fights its bar shows: twice its size and this, in blocks.
pub const BAR_MARGIN: f32 = 32.0;

/// How far from a player a giant of `size` blocks is sent to it and kept awake, along x and z
/// in blocks, at any height: the player's render distance of `render_distance` chunks and the
/// giant's size, `GIANT_VIEW_MAX` chunks at most. A giant is seen above the horizon of the
/// chunks drawn.
pub fn view_distance(render_distance: i32, size: f32) -> f32 {
    let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
    ((render_distance.max(0) * CHUNK_SIZE) as f32 + size).min((GIANT_VIEW_MAX * CHUNK_SIZE) as f32)
}

/// What the giants leave to the rest of the world from one tick to the next: the quakes to send,
/// the cells to crush, their fights, the boulders in flight and the bars shown.
#[derive(Default)]
pub struct GiantWorld {
    /// The quakes since the last broadcast (`broadcast_quakes_system`).
    pub quakes: Vec<Quake>,
    pub crush: crush::Backlog,
    /// The fight of each giant: not saved, a giant loaded starts calm.
    fights: HashMap<MobId, Fight>,
    /// The boulders the titans threw, in flight.
    boulders: Vec<MobId>,
    /// What each player was last told its bar shows (`tell`).
    told: HashMap<PlayerId, BossBar>,
}

/// How much harder a blow strikes a giant: twice while a behemoth is stunned, its weak moment
/// (`behemoth::STUNNED_BLOW`).
pub fn blow_on(mob: &ServerMob, damage: u32) -> u32 {
    let stunned = mob
        .giant
        .as_ref()
        .is_some_and(|giant| giant.pose == GiantPose::Stunned);
    if mob.kind == MobKind::Behemoth && stunned {
        damage.saturating_mul(behemoth::STUNNED_BLOW)
    } else {
        damage
    }
}

/// How a family of walkers is built and wanders, at its native size.
pub(super) struct Walker {
    /// The feet that land at each half of the walk cycle, as offsets from the centre along the
    /// giant's side (x) and its front (y), in blocks: the feet of one half land together.
    pub landings: [&'static [Vec2]; 2],
    /// The radius of a foot, in blocks.
    pub foot: f32,
    /// How high its legs go, in blocks: what a foot crushes above the ground.
    pub knee: f32,
    /// How far it walks at once, in blocks.
    pub goal: RangeInclusive<f32>,
    /// How long it stands between two walks, in ticks.
    pub pause_ticks: RangeInclusive<u32>,
    /// The chance that it roars when it stops.
    pub roar_chance: f64,
}

/// How long a roar lasts, in ticks.
const ROAR_TICKS: u32 = 60;
/// How fast a walker turns, in radians a second, at its native size: a bigger one turns slower.
const TURN_RATE: f32 = 1.2;
/// How fast its feet follow the ground up or down at least, in blocks a second.
const CLIMB_SPEED: f32 = 3.0;
/// Ticks it may stand at a wall, or over a column not loaded, before it gives its goal up.
const STUCK_TICKS: u32 = 100;
/// Its speed grows as its scale to this power: a bigger giant goes faster, its steps slower.
const SPEED_EXPONENT: f32 = 0.6;

/// How fast a giant goes over the ground, in blocks a second: its kind's speed at its native
/// size (`walk_speed`), grown sub-linearly with its scale.
pub(super) fn speed(kind: MobKind, giant: &Giant) -> f32 {
    kind.walk_speed() * giant.scale(kind).powf(SPEED_EXPONENT)
}

/// How far a giant of `kind` turns in a tick of `delta` seconds, in radians: a bigger one
/// slower.
pub(super) fn turn_step(kind: MobKind, giant: &Giant, delta: f32) -> f32 {
    TURN_RATE / giant.scale(kind).max(0.01).sqrt() * delta
}

/// How many chunks under a chunk not loaded `flies_through` looks for one that is.
const SKY_CHUNKS: i32 = 24;

/// Whether a giant or a boulder flies through `chunk`: one loaded, or the sky over the world,
/// which a server never loads high over its players (a chunk under it is loaded).
pub(super) fn flies_through(chunks: &ChunkMap, chunk: IVec3) -> bool {
    (0..=SKY_CHUNKS).any(|down| chunks.is_chunk_loaded(chunk - IVec3::Y * down))
}

/// What lies under a column (`ground`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ground {
    /// The height a giant's feet stand at: the top of the highest cell a giant stands on.
    At(i32),
    /// A chunk on the way is not loaded.
    Unloaded,
    /// Nothing to stand on as far down as it looked.
    None,
}

/// The ground under `column` (x and z), from `heights` (the top, then the bottom) down: the top
/// of the highest solid cell that is not soft (`crush::is_soft`: the plants, leaves and wood a
/// giant walks through). A chunk not loaded above `level` is passed as air, the sky over the
/// chunks a server holds; one at or below it leaves the ground unknown (`Ground::Unloaded`).
pub(super) fn ground(
    chunks: &ChunkMap,
    column: Vec2,
    (top, bottom): (i32, i32),
    level: i32,
) -> Ground {
    let (x, z) = (column.x.floor() as i32, column.y.floor() as i32);
    let mut chunk = None;
    let mut loaded = false;
    for y in (bottom..=top).rev() {
        let cell = IVec3::new(x, y, z);
        let here = global_block_to_chunk_pos(&cell);
        if chunk != Some(here) {
            loaded = chunks.is_chunk_loaded(here);
            chunk = Some(here);
        }
        if !loaded {
            if y <= level {
                return Ground::Unloaded;
            }
            continue;
        }
        let stands = chunks.get_block(cell).is_some_and(|block| {
            !crush::is_soft(block.id)
                && !matches!(block.id.get_hitbox(), shared::world::BlockHitbox::None)
        });
        if stands {
            return Ground::At(y + 1);
        }
    }
    Ground::None
}

/// The ground a walker of `size` with its feet at `feet` finds under `at`: looked for from half
/// its size above its feet down to its size below them (`ground`).
pub(super) fn ground_near(chunks: &ChunkMap, feet: Vec3, size: f32, at: Vec3) -> Ground {
    let top = (feet.y + size / 2.0).ceil() as i32;
    let bottom = (feet.y - size).floor() as i32;
    ground(chunks, at.xz(), (top, bottom), feet.y.floor() as i32)
}

/// A foot that came down, or a pair of them.
pub(super) struct Footfall {
    /// Where each foot came down, on the ground under it.
    feet: Vec<Vec3>,
    /// The giant's size, its foot's radius and its knee, in blocks.
    size: f32,
    foot: f32,
    knee: f32,
    /// The box of its body, which goes through the trees.
    body: (Vec3, Vec3),
}

/// Walks, flies, turns and fights the giants that are awake; crushes what their feet and blows
/// came down on (if the world's rule `giant_breaking` lets them) and keeps their quakes for the
/// broadcast; flies the boulders; bursts what burst; takes the giants whose fall is over out of
/// the world, with what they leave.
pub fn giants_system(mut world_map: ResMut<ServerWorldMap>, rules: Option<Res<WorldRules>>) {
    shared::perf_scope!("server.mobs.giants");
    let rules = rules.as_deref().copied().unwrap_or_default();
    let breaking = rules.giant_breaking;
    let map = world_map.as_mut();
    let mut footfalls = Vec::new();
    let mut deeds = Deeds::default();
    let rng = &mut rand::thread_rng();
    {
        let ServerWorldMap {
            mobs,
            chunks,
            changed_mobs,
            awake_mobs,
            players,
            giants:
                GiantWorld {
                    crush: backlog,
                    fights,
                    boulders,
                    ..
                },
            difficulty,
            ..
        } = &mut *map;
        fights.retain(|id, _| mobs.contains_key(id));
        let mut around = Around {
            chunks,
            players,
            backlog,
            breaking,
            difficulty: *difficulty,
            deeds: &mut deeds,
            delta: shared::WORLD_TICK_SECS,
        };
        awake_mobs.for_each_mut(mobs, |id, mob| {
            if !mob.kind.is_giant() {
                return;
            }
            let fight = fights.entry(id).or_default();
            if step(id, mob, fight, &mut around, rng, &mut footfalls) {
                changed_mobs.insert(id);
            }
        });
        // the boulders in flight
        boulders.retain(|id| {
            let Some(boulder) = mobs.get_mut(id) else {
                return false;
            };
            if titan::fly_boulder(boulder, &mut around) {
                changed_mobs.insert(*id);
                return true;
            }
            mobs.remove(id);
            changed_mobs.remove(id);
            false
        });
    }
    for footfall in footfalls {
        let at = footfall.feet.iter().sum::<Vec3>() / footfall.feet.len().max(1) as f32;
        deeds.quakes.push(Quake {
            at,
            power: footfall.size,
            kind: QuakeKind::Step,
        });
        if breaking {
            for &foot in &footfall.feet {
                crush::footfall(
                    &map.chunks,
                    &mut map.giants.crush,
                    foot,
                    (footfall.foot, footfall.knee),
                    footfall.size,
                );
            }
            crush::body(
                &map.chunks,
                &mut map.giants.crush,
                footfall.body,
                footfall.size,
            );
        }
    }
    let Deeds {
        quakes,
        blasts,
        boulders,
        ended,
    } = deeds;
    map.giants.quakes.extend(quakes);
    for (at, power, blow) in blasts {
        let blast = Blast {
            at,
            power,
            breaks: breaking,
            only: None,
            // hurt below as the giant's blow, which the death screen names
            hurts: false,
            stops: Vec::new(),
        };
        let outcome = explode(map, &rules, &blast, rng);
        for (id, points) in outcome.hits {
            if let Some(player) = map.players.get_mut(&id) {
                player.hurt(points, blow);
            }
        }
    }
    for boulder in boulders {
        let id = crate::mob::add_mob(&mut map.mobs, &mut map.changed_mobs, boulder);
        map.giants.boulders.push(id);
    }
    for id in ended {
        end(map, id, breaking, rng);
    }
    if !breaking {
        map.giants.crush.clear();
        return;
    }
    if map.giants.crush.is_empty() {
        return;
    }
    let portals: bevy::platform::collections::HashSet<IVec3> = map
        .chunks
        .portals()
        .iter()
        .flat_map(|portal| portal.cells().collect::<Vec<_>>())
        .collect();
    let ServerWorldMap {
        chunks,
        giants,
        tnt,
        players,
        ..
    } = map;
    let bodies: Vec<(Vec3, Vec3)> = players
        .values()
        .map(|player| {
            let half = player.half_size();
            (player.position - half, player.position + half)
        })
        .collect();
    let occupied = |cell: IVec3| {
        let (low, high) = (cell.as_vec3(), cell.as_vec3() + Vec3::ONE);
        bodies
            .iter()
            .any(|&(min, max)| min.cmplt(high).all() && max.cmpgt(low).all())
    };
    giants.crush.run(
        chunks,
        |cell| portals.contains(&cell) || tnt.shielded(cell),
        occupied,
    );
}

/// One tick of the giant `mob`: returns whether it moved, turned or changed its pose.
fn step(
    id: MobId,
    mob: &mut ServerMob,
    fight: &mut Fight,
    around: &mut Around,
    rng: &mut impl Rng,
    footfalls: &mut Vec<Footfall>,
) -> bool {
    mob.hurt_ticks = mob.hurt_ticks.saturating_sub(1);
    mob.attack_wait = mob.attack_wait.saturating_sub(1);
    if !mob.position.is_finite() {
        return false;
    }
    let Some(mut giant) = mob.giant.take() else {
        return false;
    };
    let before = (
        mob.position,
        mob.rotation,
        giant.pose,
        giant.poses,
        giant.aim,
    );
    match mob.kind {
        MobKind::EmberWyrm => wyrm::step(id, mob, &mut giant, fight, around, rng),
        MobKind::Titan => titan::step(id, mob, &mut giant, fight, around, rng, footfalls),
        MobKind::Behemoth => behemoth::step(id, mob, &mut giant, fight, around, rng, footfalls),
        _ => {}
    }
    mob.action = match giant.pose {
        GiantPose::Walk | GiantPose::Charge | GiantPose::Fly => MobAction::Walk,
        _ => MobAction::Idle,
    };
    let changed = before
        != (
            mob.position,
            mob.rotation,
            giant.pose,
            giant.poses,
            giant.aim,
        );
    mob.giant = Some(giant);
    changed
}

/// The yaw of `rotation`, about y: 0 facing +z.
fn yaw_of(rotation: Quat) -> f32 {
    rotation.to_euler(EulerRot::YXZ).0
}

/// `angle` brought within -π..π.
fn wrap(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// Its feet follow the ground under its centre, eased, at least as fast as `speed`.
fn settle(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    size: f32,
    feet: &mut Vec3,
    speed: f32,
    delta: f32,
) {
    if let Ground::At(floor) = ground_near(chunks, *feet, size, *feet) {
        let climb = CLIMB_SPEED.max(speed) * delta;
        feet.y += (floor as f32 - feet.y).clamp(-climb, climb);
    }
    mob.position = *feet + Vec3::Y * mob.height / 2.0;
}

/// A walker stands where it is, its feet on the ground.
pub(super) fn stand(mob: &mut ServerMob, giant: &mut Giant, chunks: &ChunkMap, delta: f32) {
    let mut feet = fight::feet(mob);
    giant.mind.speed = 0.0;
    mob.velocity = Vec3::ZERO;
    settle(mob, chunks, giant.size, &mut feet, 0.0, delta);
}

/// What a stride of a walker toward a point came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stride {
    /// It went on.
    Went,
    /// It is there, within half a stride.
    There,
    /// A rise of more than half its size ahead: it stopped.
    Wall,
    /// A drop of more than its size ahead, or ground not loaded: it stopped.
    Edge,
}

/// One tick of a walker going to `goal` at `speed` blocks a second, in `pose` (a walk, a
/// charge): it turns to it, slower the bigger, and goes slower while it turns; its feet follow
/// the ground, and a foot lands at each half of its stride.
#[allow(clippy::too_many_arguments)]
pub(super) fn stride(
    mob: &mut ServerMob,
    giant: &mut Giant,
    chunks: &ChunkMap,
    delta: f32,
    walker: &Walker,
    (goal, speed, pose): (Vec3, f32, GiantPose),
    footfalls: &mut Vec<Footfall>,
) -> Stride {
    let kind = mob.kind;
    let scale = giant.scale(kind);
    let size = giant.size;
    let mut feet = fight::feet(mob);
    let stride = kind.props().giant.map_or(1.0, |props| props.stride) * scale;
    let ground_at = |at: Vec3| ground_near(chunks, feet, size, at);
    let to = (goal - feet).xz();
    if to.length() < (stride / 2.0).max(2.0) {
        return Stride::There;
    }

    let yaw = yaw_of(mob.rotation);
    let off = wrap(to.x.atan2(to.y) - yaw);
    let most = turn_step(kind, giant, delta);
    let yaw = yaw + off.clamp(-most, most);
    mob.rotation = Quat::from_rotation_y(yaw);
    let forward = Vec3::new(yaw.sin(), 0.0, yaw.cos());
    let speed = speed * (1.0 - (off.abs() / PI).min(1.0) * 0.8);
    let next = feet + forward * speed * delta;

    // the ground ahead, a stride away: a rise of more than half its size, a drop of more than
    // its size or chunks not loaded stop it
    let ahead = ground_at(feet + forward * stride);
    let blocked = match ahead {
        Ground::At(floor) if floor as f32 - feet.y > size / 2.0 => Some(Stride::Wall),
        Ground::At(floor) if feet.y - floor as f32 > size => Some(Stride::Edge),
        Ground::At(_) => None,
        Ground::Unloaded | Ground::None => Some(Stride::Edge),
    };
    let blocked = blocked.or((!matches!(ground_at(next), Ground::At(_))).then_some(Stride::Edge));
    if let Some(blocked) = blocked {
        giant.mind.speed = 0.0;
        mob.velocity = Vec3::ZERO;
        settle(mob, chunks, size, &mut feet, 0.0, delta);
        return blocked;
    }

    let from = feet;
    feet.x = next.x;
    feet.z = next.z;
    settle(mob, chunks, size, &mut feet, speed, delta);
    mob.velocity = (feet - from) / delta;
    giant.mind.speed = speed;
    giant.take_pose(pose);

    // a foot lands at each half of the cycle
    let gait = giant.mind.gait + speed * delta / stride;
    let (was, now) = ((giant.mind.gait * 2.0).floor(), (gait * 2.0).floor());
    giant.mind.gait = gait.rem_euclid(1.0);
    if now == was {
        return Stride::Went;
    }
    let half = (now as i64).rem_euclid(2) as usize;
    let rotation = mob.rotation;
    let landed = walker.landings[half]
        .iter()
        .map(|offset| {
            let at = feet + rotation * Vec3::new(offset.x, 0.0, offset.y) * scale;
            match ground_near(chunks, feet, size, at) {
                Ground::At(floor) => at.with_y(floor as f32),
                _ => at,
            }
        })
        .collect();
    let half_box = Vec3::new(mob.width, mob.height, mob.depth) / 2.0;
    footfalls.push(Footfall {
        feet: landed,
        size,
        foot: walker.foot * scale,
        knee: walker.knee * scale,
        body: (
            mob.position - half_box.with_y(half_box.y - 1.0),
            mob.position + half_box,
        ),
    });
    Stride::Went
}

/// One tick of a walker at peace: it stands out its pause or its roar, picks a goal, and walks
/// to it (`stride`), turning away from what stops it.
pub(super) fn wander(
    mob: &mut ServerMob,
    giant: &mut Giant,
    chunks: &ChunkMap,
    delta: f32,
    rng: &mut impl Rng,
    walker: &Walker,
    footfalls: &mut Vec<Footfall>,
) {
    let kind = mob.kind;
    let feet = fight::feet(mob);
    let home = *giant.mind.home.get_or_insert(feet);
    let stride_length = kind.props().giant.map_or(1.0, |props| props.stride) * giant.scale(kind);

    // it stands out its pause or its roar
    if giant.mind.wait > 0 {
        giant.mind.wait -= 1;
        if giant.mind.wait == 0 && giant.pose == GiantPose::Roar {
            giant.take_pose(GiantPose::Idle);
            giant.mind.wait = rng.gen_range(walker.pause_ticks.clone());
        }
        stand(mob, giant, chunks, delta);
        return;
    }
    let Some(goal) = giant.mind.goal else {
        // a walk away from where it is, or back towards its home once it went far
        let length = rng.gen_range(walker.goal.clone());
        let angle = rng.gen_range(0.0..TAU);
        let from = if feet.xz().distance(home.xz()) > *walker.goal.end() {
            home
        } else {
            feet
        };
        giant.mind.goal = Some(from + Vec3::new(angle.sin(), 0.0, angle.cos()) * length);
        giant.mind.stuck = 0;
        return;
    };
    let there = (goal - feet).xz().length() < (stride_length / 2.0).max(2.0);
    if there || giant.mind.stuck > STUCK_TICKS {
        // there, or given up: it stands a while, now and then roaring first
        giant.mind.goal = None;
        if rng.gen_bool(walker.roar_chance) {
            giant.take_pose(GiantPose::Roar);
            giant.mind.wait = ROAR_TICKS;
        } else {
            giant.take_pose(GiantPose::Idle);
            giant.mind.wait = rng.gen_range(walker.pause_ticks.clone());
        }
        giant.mind.speed = 0.0;
        mob.velocity = Vec3::ZERO;
        return;
    }
    let speed = speed(kind, giant);
    match stride(
        mob,
        giant,
        chunks,
        delta,
        walker,
        (goal, speed, GiantPose::Walk),
        footfalls,
    ) {
        Stride::Went | Stride::There => {
            giant.mind.stuck = giant.mind.stuck.saturating_sub(1);
        }
        Stride::Wall | Stride::Edge => {
            giant.mind.stuck += 1;
            // a new goal beside, turning back
            let unloaded = matches!(
                ground_near(
                    chunks,
                    feet,
                    giant.size,
                    feet + mob.rotation * Vec3::Z * stride_length
                ),
                Ground::Unloaded
            );
            if !unloaded && giant.mind.stuck % 20 == 1 {
                let yaw = yaw_of(mob.rotation);
                let away = yaw + PI + rng.gen_range(-PI / 2.0..PI / 2.0);
                let length = rng.gen_range(walker.goal.clone()) / 2.0;
                giant.mind.goal = Some(feet + Vec3::new(away.sin(), 0.0, away.cos()) * length);
            }
            giant.take_pose(GiantPose::Idle);
        }
    }
}

/// The giant `id`'s fall is over: it is taken out of the world (the clients see it go as
/// slain), the players near beat it, its spoils and its experience drop where it stood, and a
/// titan's body becomes its cairn (if the giants may change the world).
fn end(map: &mut ServerWorldMap, id: MobId, breaking: bool, rng: &mut impl Rng) {
    map.changed_mobs.remove(&id);
    map.giants.fights.remove(&id);
    let Some(mob) = map.mobs.remove(&id) else {
        return;
    };
    map.slain_mobs.insert(id);
    let size = mob.giant.as_ref().map_or(1.0, |giant| giant.size);
    let feet = fight::feet(&mob);
    let reach = size * 2.0 + BAR_MARGIN;
    for player in map.players.values_mut() {
        if player.position.distance(mob.position) <= reach {
            player.beat(mob.kind);
        }
    }
    // where it stood: a titan's cairn rises ahead of its feet
    let back = mob.rotation * Vec3::NEG_Z * 2.0;
    let spot = feet + back + Vec3::Y;
    let mut drops = fight::spoils(size);
    drops.extend(crate::mob::combat::loot(&mob, rng));
    crate::mob::combat::drop_loot(&mut map.dropped_items, drops, spot);
    map.dropped_items
        .drop_orb(fight::experience(&mob), spot, rng);
    if mob.kind == MobKind::Titan && breaking {
        titan::cairn(
            &map.chunks,
            &mut map.giants.crush,
            (feet, mob.rotation),
            size,
            rng,
        );
    }
}

/// A giant of `kind` and `size` blocks (its native size when none), summoned by `player` with
/// `/giant`: about one and a half sizes in front of it, on the ground, facing it; a wyrm in the
/// air over there. Returns the answer to the command.
pub fn summon(
    map: &mut ServerWorldMap,
    player: PlayerId,
    kind: MobKind,
    size: Option<f32>,
) -> String {
    let Some(player) = map.players.get(&player) else {
        return String::new();
    };
    let size = giants::clamp_size(size.or(kind.native_size()).unwrap_or(16.0));
    let look = player.camera_transform.forward().as_vec3().with_y(0.0);
    let way = look.normalize_or(Vec3::Z);
    let feet = player.position - Vec3::Y * player.height / 2.0;
    let at = feet + way * size * 1.5;
    let top = (feet.y + size * 2.0).ceil() as i32;
    let floor = match ground(
        &map.chunks,
        at.xz(),
        (top, top - 512),
        feet.y.floor() as i32,
    ) {
        Ground::At(floor) => floor as f32,
        Ground::Unloaded | Ground::None => feet.y,
    };
    let mut giant_feet = at.with_y(floor);
    if kind == MobKind::EmberWyrm {
        giant_feet.y += 16.0 + size * 0.8;
    }
    let mut mob = ServerMob::new_giant(kind, giant_feet, size);
    let back = -way;
    mob.rotation = Quat::from_rotation_y(back.x.atan2(back.z));
    crate::mob::add_mob(&mut map.mobs, &mut map.changed_mobs, mob);
    format!(
        "Summoned a {} of {size:.0} blocks at {:.0} {:.0} {:.0}",
        kind.display_name(),
        giant_feet.x,
        giant_feet.y,
        giant_feet.z
    )
}

/// The giant nearest to `player` that still stands, within `GIANT_VIEW_MAX` chunks, is dealt its
/// death (`/giant kill`): it falls, lies and leaves what it leaves as one slain does
/// (`giants_system`). Returns the answer to the command.
pub fn fell(map: &mut ServerWorldMap, player: PlayerId) -> String {
    let Some(at) = map.players.get(&player).map(|player| player.position) else {
        return String::new();
    };
    let most = (GIANT_VIEW_MAX * CHUNK_SIZE) as f32;
    let nearest = map
        .mobs
        .iter_mut()
        .filter(|(_, mob)| mob.kind.is_giant() && mob.damage < mob.max_health())
        .map(|(&id, mob)| (mob.position.distance(at), id, mob))
        .filter(|(distance, ..)| *distance <= most)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, id, mob)) = nearest else {
        return "No giant stands near".to_string();
    };
    mob.damage = mob.max_health();
    let name = mob.kind.display_name();
    map.changed_mobs.insert(id);
    format!("The {name} falls")
}

/// Tells each player what its bar shows, when that changed: the nearest giant that fights
/// (it has a prey, or is falling dead) within twice its size and `BAR_MARGIN`, with its size.
fn tell(map: &mut ServerWorldMap) -> Vec<(PlayerId, ServerToClientMessage)> {
    let fighting: Vec<&ServerMob> = map
        .mobs
        .values()
        .filter(|mob| mob.kind.is_giant() && matches!(mob.target, MobTarget::Player(_)))
        .collect();
    let told = &mut map.giants.told;
    told.retain(|id, _| map.players.contains_key(id));
    let mut messages = Vec::new();
    for player in map.players.values() {
        let shown = fighting
            .iter()
            .filter_map(|mob| {
                let size = mob.giant.as_ref()?.size;
                let distance = mob.position.distance(player.position);
                (distance <= size * 2.0 + BAR_MARGIN).then_some((mob, size, distance))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(mob, size, _)| BossBar {
                kind: mob.kind,
                health: mob.max_health().saturating_sub(mob.damage),
                max_health: mob.max_health(),
                size: Some(size.round().clamp(0.0, u16::MAX as f32) as u16),
            });
        if told.get(&player.id).copied() != shown {
            messages.push((player.id, ServerToClientMessage::BossBar(shown)));
            match shown {
                Some(bar) => told.insert(player.id, bar),
                None => told.remove(&player.id),
            };
        }
    }
    messages
}

/// Sends each quake of the tick to the players within its reach (`Quake::reach`), in the
/// envelope of the features, and to each player the bar of the giant it fights (`tell`).
pub fn broadcast_quakes_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
) {
    for (player, message) in tell(&mut world_map) {
        server.send_game_message(player, message);
    }
    let quakes = std::mem::take(&mut world_map.giants.quakes);
    if quakes.is_empty() {
        return;
    }
    let most = (GIANT_VIEW_MAX * CHUNK_SIZE) as f32;
    for quake in quakes {
        let Ok(message) = quake.encode() else {
            continue;
        };
        let reach = quake.reach().min(most);
        for player in world_map.players.values() {
            if player.position.distance(quake.at) <= reach {
                server
                    .send_game_message(player.id, ServerToClientMessage::Feature(message.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use shared::players::game_mode::MAX_HEALTH;
    use shared::world::{BlockData, BlockDirection, BlockId};

    /// The floor's top cells are at this height, the feet of the giants on them one above.
    const FLOOR: i32 = 0;
    /// The floor spans x from -16 to `FLOOR_END` - 1, z from -16 to 15.
    const FLOOR_END: i32 = 160;

    fn block(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    /// A world of `floor` blocks at `FLOOR`, with `cover` on them, and a titan of `size` at the
    /// origin, its goal far along +x.
    fn world(size: f32, floor: BlockId, cover: Option<BlockId>) -> ServerWorldMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-32, -32, -32), IVec3::new(191, 47, 31));
        for x in -16..FLOOR_END {
            for z in -16..16 {
                chunks.set_block(IVec3::new(x, FLOOR, z), block(floor));
                if let Some(cover) = cover {
                    chunks.set_block(IVec3::new(x, FLOOR + 1, z), block(cover));
                }
            }
        }
        let feet = Vec3::new(0.5, (FLOOR + 1) as f32, 0.5);
        let mut titan = ServerMob::new_giant(MobKind::Titan, feet, size);
        titan.rotation = Quat::from_rotation_y(PI / 2.0);
        titan.giant.as_mut().unwrap().mind.goal = Some(Vec3::new(1000.0, feet.y, 0.5));
        ServerWorldMap {
            chunks,
            mobs: [(1, titan)].into(),
            ..Default::default()
        }
    }

    /// Runs `ticks` ticks of `giants_system` on `map` under `rules`, calling `each` after each.
    fn run(
        map: ServerWorldMap,
        rules: WorldRules,
        ticks: u32,
        mut each: impl FnMut(&ServerWorldMap),
    ) -> ServerWorldMap {
        let mut world = World::new();
        world.insert_resource(map);
        world.insert_resource(rules);
        for _ in 0..ticks {
            world.run_system_once(giants_system).unwrap();
            each(world.resource::<ServerWorldMap>());
        }
        world.remove_resource::<ServerWorldMap>().unwrap()
    }

    /// Ticks enough for a titan of `size` to cover its first step and more.
    fn ticks_for_a_step(size: f32) -> u32 {
        let giant = Giant::new(size);
        let stride = MobKind::Titan.props().giant.unwrap().stride * giant.scale(MobKind::Titan);
        let seconds = stride / speed(MobKind::Titan, &giant);
        (seconds * shared::WORLD_TICKS_PER_SECOND as f32).ceil() as u32 + 10
    }

    fn the_titan(map: &ServerWorldMap) -> &ServerMob {
        &map.mobs[&1]
    }

    #[test]
    fn a_footfall_crushes_the_leaves_it_comes_down_on_but_never_the_bedrock() {
        let size = 64.0;
        let map = world(size, BlockId::Bedrock, Some(BlockId::OakLeaves));
        let map = run(map, WorldRules::default(), ticks_for_a_step(size), |_| {});
        let feet: Vec<Vec3> = map.giants.quakes.iter().map(|quake| quake.at).collect();
        assert!(!feet.is_empty(), "it walked a step");
        for foot in feet {
            let cell = foot.floor().as_ivec3().with_y(FLOOR);
            assert_eq!(map.chunks.get_block(cell + IVec3::Y), None, "{cell}");
            assert_eq!(
                map.chunks.get_block(cell).map(|b| b.id),
                Some(BlockId::Bedrock)
            );
        }
        // no foot sank into the bedrock anywhere
        for x in -16..FLOOR_END {
            for z in -16..16 {
                let cell = IVec3::new(x, FLOOR, z);
                assert_eq!(
                    map.chunks.get_block(cell).map(|b| b.id),
                    Some(BlockId::Bedrock)
                );
            }
        }
    }

    #[test]
    fn with_giant_breaking_off_a_giant_breaks_nothing() {
        let size = 64.0;
        let map = world(size, BlockId::Grass, Some(BlockId::OakLeaves));
        let rules = WorldRules {
            giant_breaking: false,
            ..Default::default()
        };
        let map = run(map, rules, ticks_for_a_step(size) * 2, |_| {});
        assert!(
            !map.giants.quakes.is_empty(),
            "it walked and shook the ground"
        );
        for x in -16..FLOOR_END {
            for z in -16..16 {
                let cell = IVec3::new(x, FLOOR, z);
                assert_eq!(
                    map.chunks.get_block(cell).map(|b| b.id),
                    Some(BlockId::Grass)
                );
                let cover = map.chunks.get_block(cell + IVec3::Y).map(|b| b.id);
                assert_eq!(cover, Some(BlockId::OakLeaves), "{cell}");
            }
        }
    }

    #[test]
    fn a_big_giant_sinks_its_footprint_and_treads_the_grass_into_dirt_a_small_one_does_not_sink() {
        for size in [16.0, 64.0] {
            let map = world(size, BlockId::Grass, None);
            let map = run(map, WorldRules::default(), ticks_for_a_step(size), |_| {});
            let foot = map.giants.quakes.first().expect("it walked a step").at;
            let cell = foot.floor().as_ivec3().with_y(FLOOR);
            let top = map.chunks.get_block(cell).map(|b| b.id);
            if crush::sink(size) > 0 {
                assert_eq!(top, None, "a giant of {size} sinks its footprint");
            } else {
                assert_eq!(
                    top,
                    Some(BlockId::Dirt),
                    "a giant of {size} treads the grass"
                );
            }
        }
    }

    #[test]
    fn a_walker_climbs_a_rise_gradually_and_turns_away_from_a_wall_higher_than_half_its_size() {
        let size = 16.0;
        for (rise, climbs) in [(size / 2.0 - 2.0, true), (size / 2.0 + 2.0, false)] {
            let mut map = world(size, BlockId::Stone, None);
            let wall = 12;
            for x in wall..FLOOR_END {
                for z in -16..16 {
                    for y in FLOOR + 1..=FLOOR + rise as i32 {
                        map.chunks
                            .set_block(IVec3::new(x, y, z), block(BlockId::Stone));
                    }
                }
            }
            let top = (FLOOR + 1) as f32 + rise.floor();
            let mut last = the_titan(&map).position;
            let most = CLIMB_SPEED.max(speed(MobKind::Titan, &Giant::new(size)))
                * shared::WORLD_TICK_SECS
                + 1e-3;
            let map = run(map, WorldRules::default(), 400, |map| {
                let now = the_titan(map).position;
                assert!((now.y - last.y).abs() <= most, "{last} to {now}: no leap");
                last = now;
            });
            let titan = the_titan(&map);
            let feet = titan.position.y - titan.height / 2.0;
            if climbs {
                assert!(titan.position.x > wall as f32, "it went on");
                assert!((feet - top).abs() < 0.5, "it stands on the rise: {feet}");
            } else {
                assert!(feet < FLOOR as f32 + 1.5, "it stayed below: {feet}");
                assert!(
                    titan.position.x < wall as f32,
                    "it never went into the wall"
                );
            }
        }
    }

    #[test]
    fn a_walker_does_not_walk_onto_chunks_that_are_not_loaded() {
        let size = 16.0;
        let mut map = world(size, BlockId::Stone, None);
        // its chunks end two chunks ahead
        let edge = 2.0 * CHUNK_SIZE as f32;
        let mut chunks = ChunkMap::with_loaded_region(
            IVec3::new(-32, -32, -32),
            IVec3::new(edge as i32 - 1, 47, 31),
        );
        for x in -16..edge as i32 {
            for z in -16..16 {
                chunks.set_block(IVec3::new(x, FLOOR, z), block(BlockId::Stone));
            }
        }
        map.chunks = chunks;
        let map = run(map, WorldRules::default(), 600, |_| {});
        assert!(
            the_titan(&map).position.x < edge,
            "it stayed on the loaded chunks"
        );
    }

    #[test]
    fn a_wyrm_flies_high_over_the_ground_about_its_home() {
        let mut map = world(20.0, BlockId::Stone, None);
        let wide = 96;
        map.chunks = ChunkMap::with_loaded_region(
            IVec3::new(-wide, -32, -wide),
            IVec3::new(wide - 1, 47, wide - 1),
        );
        for x in -wide..wide {
            for z in -wide..wide {
                map.chunks
                    .set_block(IVec3::new(x, FLOOR, z), block(BlockId::Stone));
            }
        }
        let home = Vec3::new(0.5, (FLOOR + 1) as f32, 0.5);
        map.mobs = [(1, ServerMob::new_giant(MobKind::EmberWyrm, home, 20.0))].into();
        let map = run(map, WorldRules::default(), 600, |_| {});
        let wyrm = the_titan(&map);
        let giant = wyrm.giant.as_ref().unwrap();
        assert_eq!(giant.pose, GiantPose::Fly);
        let above = wyrm.position.y - wyrm.height / 2.0 - (FLOOR + 1) as f32;
        assert!(above > giant.size / 2.0, "it flies high: {above}");
        let away = (wyrm.position - home).xz().length();
        assert!(
            away < 4.0 * giant.size + 2.0 * wyrm::CIRCLE,
            "it keeps near home: {away}"
        );
    }

    #[test]
    fn a_giant_is_seen_farther_than_the_render_distance_by_its_size_up_to_a_bound() {
        let blocks = |chunks: i32| (chunks * CHUNK_SIZE) as f32;
        assert_eq!(view_distance(8, 64.0), blocks(8) + 64.0);
        assert!(view_distance(8, 128.0) > view_distance(8, 16.0));
        assert_eq!(view_distance(GIANT_VIEW_MAX, 64.0), blocks(GIANT_VIEW_MAX));
        assert_eq!(view_distance(8, f32::NAN), blocks(8));
    }

    fn player_at(id: PlayerId, at: Vec3) -> shared::players::Player {
        let mut player =
            shared::players::Player::new(id, format!("p{id}"), at, Transform::default());
        player.position = at;
        player
    }

    /// The titan of `world` stands still, angry at the player `prey` (as after a blow).
    fn angry_titan(map: &mut ServerWorldMap, prey: PlayerId) {
        let titan = map.mobs.get_mut(&1).unwrap();
        titan.target = MobTarget::Player(prey);
        let giant = titan.giant.as_mut().unwrap();
        giant.mind.goal = None;
        giant.mind.wait = u32::MAX / 2;
    }

    /// Runs `giants_system` until `done` holds, at most `most` ticks; returns the map.
    fn run_until(
        map: ServerWorldMap,
        rules: WorldRules,
        most: u32,
        mut done: impl FnMut(&ServerWorldMap) -> bool,
    ) -> ServerWorldMap {
        let mut world = World::new();
        world.insert_resource(map);
        world.insert_resource(rules);
        for _ in 0..most {
            world.run_system_once(giants_system).unwrap();
            if done(world.resource::<ServerWorldMap>()) {
                break;
            }
        }
        world.remove_resource::<ServerWorldMap>().unwrap()
    }

    fn quakes(map: &ServerWorldMap, kind: QuakeKind) -> Vec<Quake> {
        map.giants
            .quakes
            .iter()
            .filter(|quake| quake.kind == kind)
            .copied()
            .collect()
    }

    fn block_at(map: &ServerWorldMap, cell: IVec3) -> Option<BlockId> {
        map.chunks.get_block(cell).map(|block| block.id)
    }

    /// A titan of `size` at the origin on a floor of stone over bedrock, angry at a player at
    /// its feet, stomps under `rules`: what the stomp did to the floor where its foot came
    /// down, and to the player.
    fn stomp(size: f32, rules: WorldRules) -> (ServerWorldMap, Quake, (u32, Vec3)) {
        let mut map = world(size, BlockId::Stone, None);
        for x in -16..FLOOR_END {
            for z in -16..16 {
                map.chunks
                    .set_block(IVec3::new(x, FLOOR - 1, z), block(BlockId::Bedrock));
            }
        }
        let at_feet = Vec3::new(4.5, (FLOOR + 1) as f32 + 0.9, 0.5);
        map.players = [(1, player_at(1, at_feet))].into();
        angry_titan(&mut map, 1);
        let mut hit = None;
        let map = run_until(map, rules, 2000, |map| {
            if hit.is_none() && !quakes(map, QuakeKind::Slam).is_empty() {
                let player = &map.players[&1];
                hit = Some((player.health, player.velocity));
            }
            // the crush runs out after the slam
            hit.is_some() && map.giants.crush.is_empty()
        });
        let slam = *quakes(&map, QuakeKind::Slam).first().expect("it stomped");
        (map, slam, hit.unwrap())
    }

    #[test]
    fn a_stomp_crushes_the_ground_its_size_breaks_and_hurts_and_throws_the_player_at_its_feet() {
        for size in [16.0, 64.0] {
            let (map, slam, (health, velocity)) = stomp(size, WorldRules::default());
            assert!(health < MAX_HEALTH, "{size}: hurt");
            assert!(velocity.y > 0.0, "{size}: thrown up: {velocity}");
            let under = slam.at.floor().as_ivec3().with_y(FLOOR);
            let breaks = crush::crushed_from(BlockId::Stone).is_some_and(|from| from <= size);
            let expected = if breaks { None } else { Some(BlockId::Stone) };
            assert_eq!(
                block_at(&map, under),
                expected,
                "{size}: the stone under its foot"
            );
            assert_eq!(block_at(&map, under - IVec3::Y), Some(BlockId::Bedrock));
        }
    }

    #[test]
    fn with_giant_breaking_off_a_stomp_breaks_nothing_and_still_hurts() {
        let rules = WorldRules {
            giant_breaking: false,
            ..Default::default()
        };
        let (map, _, (health, _)) = stomp(64.0, rules);
        assert!(health < MAX_HEALTH, "hurt");
        for x in -16..FLOOR_END {
            for z in -16..16 {
                let cell = IVec3::new(x, FLOOR, z);
                assert_eq!(block_at(&map, cell), Some(BlockId::Stone), "{cell}");
            }
        }
    }

    #[test]
    fn a_player_staying_at_the_feet_of_a_titan_angers_it_and_one_far_does_not() {
        for (away, angers) in [(3.0, true), (60.0, false)] {
            let mut map = world(16.0, BlockId::Stone, None);
            let at = Vec3::new(0.5 + away, (FLOOR + 1) as f32 + 0.9, 0.5);
            map.players = [(1, player_at(1, at))].into();
            angry_titan(&mut map, 1);
            map.mobs.get_mut(&1).unwrap().target = MobTarget::None;
            let map = run(map, WorldRules::default(), 200, |_| {});
            let angry = matches!(the_titan(&map).target, MobTarget::Player(1));
            assert_eq!(angry, angers, "a player {away} blocks away");
        }
    }

    #[test]
    fn a_charge_into_stone_too_hard_for_its_size_stuns_the_behemoth_before_the_wall() {
        let size = 12.0;
        assert!(crush::crushed_from(BlockId::Stone).is_some_and(|from| from > size));
        let mut map = world(size, BlockId::Stone, None);
        let wall = 24;
        for x in wall..wall + 4 {
            for z in -16..16 {
                for y in FLOOR + 1..FLOOR + 24 {
                    map.chunks
                        .set_block(IVec3::new(x, y, z), block(BlockId::Stone));
                }
            }
        }
        let feet = Vec3::new(0.5, (FLOOR + 1) as f32, 0.5);
        let mut behemoth = ServerMob::new_giant(MobKind::Behemoth, feet, size);
        behemoth.rotation = Quat::from_rotation_y(PI / 2.0);
        map.mobs = [(1, behemoth)].into();
        let prey = Vec3::new(14.5, (FLOOR + 1) as f32 + 0.9, 0.5);
        map.players = [(1, player_at(1, prey))].into();
        let mut charged = false;
        let map = run_until(map, WorldRules::default(), 1000, |map| {
            let pose = map.mobs[&1].giant.as_ref().unwrap().pose;
            charged |= pose == GiantPose::Charge;
            pose == GiantPose::Stunned
        });
        let behemoth = &map.mobs[&1];
        assert!(charged, "it charged");
        assert_eq!(behemoth.giant.as_ref().unwrap().pose, GiantPose::Stunned);
        assert!(behemoth.position.x > feet.x + 1.0, "it ran");
        assert!(
            behemoth.position.x + behemoth.depth / 2.0 <= wall as f32 + 1.0,
            "it stopped at the wall"
        );
        assert!(
            map.players[&1].health < MAX_HEALTH,
            "it ran the player down"
        );
        let crash = IVec3::new(wall, FLOOR + 6, 0);
        assert_eq!(
            block_at(&map, crash),
            Some(BlockId::Stone),
            "the wall stands"
        );
    }

    #[test]
    fn a_blow_strikes_a_stunned_behemoth_harder_and_angers_but_never_kills_a_giant_outright() {
        use crate::mob::combat::wound;
        let behemoth = || ServerMob::new_giant(MobKind::Behemoth, Vec3::ZERO, 12.0);
        let (mut standing, mut stunned) = (behemoth(), behemoth());
        stunned
            .giant
            .as_mut()
            .unwrap()
            .take_pose(GiantPose::Stunned);
        assert!(!wound(&mut standing, 7, 5, Vec3::ZERO));
        assert!(!wound(&mut stunned, 7, 5, Vec3::ZERO));
        assert!(stunned.damage > standing.damage);
        assert!(
            matches!(standing.target, MobTarget::Player(7)),
            "it turns on the striker"
        );
        for (_, kind) in giants::FAMILIES {
            let mut giant = ServerMob::new_giant(kind, Vec3::ZERO, 16.0);
            let all = giant.max_health() * 2;
            assert!(
                !wound(&mut giant, 7, all, Vec3::ZERO),
                "{kind:?} falls by itself"
            );
        }
    }

    /// The cells above `FLOOR` in the box `low..=high` that hold a block.
    fn built(map: &ServerWorldMap, low: IVec3, high: IVec3) -> Vec<(IVec3, BlockId)> {
        let mut cells = Vec::new();
        for x in low.x..=high.x {
            for z in low.z..=high.z {
                for y in (FLOOR + 1).max(low.y)..=high.y {
                    let cell = IVec3::new(x, y, z);
                    if let Some(id) = block_at(map, cell) {
                        cells.push((cell, id));
                    }
                }
            }
        }
        cells
    }

    #[test]
    fn a_titan_dead_falls_and_leaves_a_cairn_ahead_of_its_feet_and_its_spoils_and_none_when_the_rule_is_off(
    ) {
        let size = 32.0;
        for breaking in [true, false] {
            let mut map = world(size, BlockId::Stone, None);
            angry_titan(&mut map, 9);
            map.mobs.get_mut(&1).unwrap().target = MobTarget::None;
            let titan = map.mobs.get_mut(&1).unwrap();
            titan.damage = titan.max_health();
            let feet = fight::feet(titan);
            let rules = WorldRules {
                giant_breaking: breaking,
                ..Default::default()
            };
            let mut gone = false;
            let map = run_until(map, rules, 4000, |map| {
                gone |= !map.mobs.contains_key(&1);
                gone && map.giants.crush.is_empty()
            });
            assert!(gone, "its fall ended");
            assert!(map.slain_mobs.contains(&1), "seen dying");
            assert!(
                !quakes(&map, QuakeKind::Crash).is_empty(),
                "it struck the ground"
            );
            assert!(!map.dropped_items.ids().is_empty(), "its spoils");
            let reach = (size * 2.0) as i32;
            let all = built(
                &map,
                IVec3::new(-16, FLOOR + 1, -16),
                IVec3::new(FLOOR_END - 1, FLOOR + reach, 15),
            );
            if !breaking {
                assert!(
                    all.is_empty(),
                    "nothing built: {:?}",
                    &all[..all.len().min(3)]
                );
                continue;
            }
            // it faced +x: its cairn lies ahead of its feet
            assert!(all.len() > 20, "a mound: {} cells", all.len());
            assert!(all.iter().all(|(cell, _)| cell.x as f32 >= feet.x - 2.0));
            let ores = [BlockId::IronOre, BlockId::GoldOre, BlockId::DiamondOre];
            assert!(
                all.iter().any(|(_, id)| ores.contains(id)),
                "ores in its heart"
            );
        }
    }

    #[test]
    fn a_boulder_bursts_where_it_lands_and_breaks_nothing_with_giant_breaking_off() {
        for breaking in [true, false] {
            let mut map = world(16.0, BlockId::Dirt, None);
            map.mobs.clear();
            let target = Vec3::new(40.5, (FLOOR + 1) as f32, 0.5);
            let boulder = titan::boulder(Vec3::new(0.5, 30.0, 0.5), target, 2.0);
            map.mobs.insert(5, boulder);
            map.giants.boulders.push(5);
            let rules = WorldRules {
                giant_breaking: breaking,
                ..Default::default()
            };
            let map = run_until(map, rules, 400, |map| !map.mobs.contains_key(&5));
            assert!(!map.mobs.contains_key(&5), "it burst");
            let impact = quakes(&map, QuakeKind::Impact);
            let at = impact.first().expect("an impact").at;
            assert!(at.distance(target) < 3.0, "where it was thrown: {at}");
            let near = |cell: IVec3| cell.as_vec3().distance(at) < 4.0;
            let mut broken = 0;
            for x in 30..50 {
                for z in -10..10 {
                    let cell = IVec3::new(x, FLOOR, z);
                    if near(cell) && block_at(&map, cell).is_none() {
                        broken += 1;
                    }
                }
            }
            assert_eq!(
                broken > 0,
                breaking,
                "a crater only where the giants may break"
            );
        }
    }

    /// Its blast hurt the player as any blast, and the death screen said "blown up".
    #[test]
    fn a_boulder_bursting_on_a_player_kills_it_as_the_titans_boulder() {
        use shared::players::game_mode::DeathCause;
        use shared::world::giants::GiantBlow;
        let mut map = world(16.0, BlockId::Dirt, None);
        map.mobs.clear();
        let target = Vec3::new(20.5, (FLOOR + 1) as f32, 0.5);
        let mut player = player_at(1, target + Vec3::Y * 0.9);
        player.health = 1;
        map.players = [(1, player)].into();
        map.mobs
            .insert(5, titan::boulder(Vec3::new(0.5, 20.0, 0.5), target, 2.0));
        map.giants.boulders.push(5);
        let map = run_until(map, WorldRules::default(), 400, |map| {
            !map.mobs.contains_key(&5)
        });
        assert_eq!(
            map.players[&1].death_cause,
            Some(DeathCause::Giant(MobKind::Titan, GiantBlow::Boulder))
        );
    }

    #[test]
    fn a_boulder_thrown_into_a_forest_goes_through_the_trees_to_the_ground() {
        let mut map = world(16.0, BlockId::Dirt, None);
        map.mobs.clear();
        // a canopy high over the ground about the target, out of reach of the burst
        let canopy = FLOOR + 12..=FLOOR + 14;
        for x in 30..50 {
            for z in -10..10 {
                for y in canopy.clone() {
                    map.chunks
                        .set_block(IVec3::new(x, y, z), block(BlockId::OakLeaves));
                }
            }
        }
        let target = Vec3::new(40.5, (FLOOR + 1) as f32, 0.5);
        let boulder = titan::boulder(Vec3::new(0.5, 30.0, 0.5), target, 2.0);
        map.mobs.insert(5, boulder);
        map.giants.boulders.push(5);
        let map = run_until(map, WorldRules::default(), 400, |map| {
            !map.mobs.contains_key(&5)
        });
        let at = quakes(&map, QuakeKind::Impact)
            .first()
            .expect("an impact")
            .at;
        assert!(
            at.y < *canopy.start() as f32 && at.distance(target) < 3.0,
            "it burst on the ground it was thrown at, under the leaves: {at}"
        );
        let holed = (30..50).any(|x| {
            canopy
                .clone()
                .any(|y| block_at(&map, IVec3::new(x, y, 0)).is_none())
        });
        assert!(holed, "its way crushed through the leaves");
    }

    #[test]
    fn a_boulder_thrown_high_flies_through_the_sky_where_no_chunk_is_loaded() {
        let mut map = world(16.0, BlockId::Dirt, None);
        map.mobs.clear();
        // the chunks end 16 blocks over the ground, as those far over the players
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-32, -32, -32), IVec3::new(191, 15, 31));
        for x in -16..FLOOR_END {
            for z in -16..16 {
                chunks.set_block(IVec3::new(x, FLOOR, z), block(BlockId::Dirt));
            }
        }
        map.chunks = chunks;
        let target = Vec3::new(120.5, (FLOOR + 1) as f32, 0.5);
        let boulder = titan::boulder(Vec3::new(0.5, 12.0, 0.5), target, 2.0);
        map.mobs.insert(5, boulder);
        map.giants.boulders.push(5);
        let mut highest = f32::MIN;
        let map = run_until(map, WorldRules::default(), 400, |map| {
            if let Some(boulder) = map.mobs.get(&5) {
                highest = highest.max(boulder.position.y);
            }
            !map.mobs.contains_key(&5)
        });
        assert!(highest > 16.0, "it went over the chunks: {highest}");
        let at = quakes(&map, QuakeKind::Impact)
            .first()
            .expect("it came down and burst")
            .at;
        assert!(at.distance(target) < 3.0, "where it was thrown: {at}");
    }

    #[test]
    fn a_titan_that_falls_on_a_forest_crushes_the_trees_where_it_lies() {
        let size = 16.0;
        let mut map = world(size, BlockId::Stone, None);
        let leaves = FLOOR + 4..=FLOOR + 9;
        for x in -16..60 {
            for z in -4..=4 {
                for y in leaves.clone() {
                    map.chunks
                        .set_block(IVec3::new(x, y, z), block(BlockId::OakLeaves));
                }
            }
        }
        let titan = map.mobs.get_mut(&1).unwrap();
        titan.damage = titan.max_health();
        let mut gone = false;
        let map = run_until(map, WorldRules::default(), 4000, |map| {
            gone |= !map.mobs.contains_key(&1);
            gone && map.giants.crush.is_empty()
        });
        assert!(gone, "its fall ended");
        let leaf = |x: i32| {
            leaves
                .clone()
                .any(|y| block_at(&map, IVec3::new(x, y, 0)) == Some(BlockId::OakLeaves))
        };
        // it faced +x: it lay from its feet to its head
        assert!((3..size as i32).all(|x| !leaf(x)), "no leaves where it lay");
        assert!(leaf(-10), "the leaves behind it stand");
    }

    #[test]
    fn a_wyrm_that_falls_on_a_forest_crushes_the_trees_where_it_lies() {
        let size = 20.0;
        let mut map = world(size, BlockId::Stone, None);
        let leaves = FLOOR + 2..=FLOOR + 6;
        for x in -16..100 {
            for z in -12..=12 {
                for y in leaves.clone() {
                    map.chunks
                        .set_block(IVec3::new(x, y, z), block(BlockId::OakLeaves));
                }
            }
        }
        let mut wyrm = ServerMob::new_giant(MobKind::EmberWyrm, Vec3::new(30.5, 40.0, 0.5), size);
        wyrm.rotation = Quat::from_rotation_y(PI / 2.0);
        wyrm.damage = wyrm.max_health();
        map.mobs = [(1, wyrm)].into();
        let mut gone = false;
        let map = run_until(map, WorldRules::default(), 4000, |map| {
            gone |= !map.mobs.contains_key(&1);
            gone && map.giants.crush.is_empty()
        });
        assert!(gone, "its fall ended");
        let crash = quakes(&map, QuakeKind::Crash);
        let at = crash
            .first()
            .expect("it struck the ground")
            .at
            .floor()
            .as_ivec3();
        let leaf = |x: i32, z: i32| {
            leaves
                .clone()
                .any(|y| block_at(&map, IVec3::new(x, y, z)) == Some(BlockId::OakLeaves))
        };
        // it faced +x: it lay along x, from its tail behind its feet to its head ahead, its
        // wings beside it
        assert!(
            (-8..=7).all(|dx| !leaf(at.x + dx, 0)),
            "no leaves along its body"
        );
        assert!(!leaf(at.x, 6), "no leaves under its wing");
        assert!(leaf(at.x + 30, 0), "the leaves past its head stand");
    }

    #[test]
    fn a_wyrm_that_lands_in_a_forest_flattens_the_trees_where_it_stands() {
        let (size, wide) = (20.0, 160);
        let mut map = world(size, BlockId::Stone, None);
        map.chunks = ChunkMap::with_loaded_region(
            IVec3::new(-wide, -32, -wide),
            IVec3::new(wide - 1, 127, wide - 1),
        );
        let leaves = FLOOR + 2..=FLOOR + 5;
        for x in -wide..wide {
            for z in -wide..wide {
                map.chunks
                    .set_block(IVec3::new(x, FLOOR, z), block(BlockId::Stone));
                if x.abs() < 100 && z.abs() < 100 {
                    for y in leaves.clone() {
                        map.chunks
                            .set_block(IVec3::new(x, y, z), block(BlockId::OakLeaves));
                    }
                }
            }
        }
        let home = Vec3::new(0.5, (FLOOR + 1) as f32, 0.5);
        map.mobs = [(1, ServerMob::new_giant(MobKind::EmberWyrm, home, size))].into();
        map.players = [(1, player_at(1, Vec3::new(30.5, (FLOOR + 1) as f32, 0.5)))].into();
        let mut world = World::new();
        world.insert_resource(map);
        world.insert_resource(WorldRules::default());
        let (mut landing, mut stood) = (false, None);
        for _ in 0..4000 {
            world.run_system_once(giants_system).unwrap();
            let mut map = world.resource_mut::<ServerWorldMap>();
            let player = map.players.get_mut(&1).unwrap();
            player.health = MAX_HEALTH;
            player.velocity = Vec3::ZERO;
            let wyrm = &map.mobs[&1];
            let pose = wyrm.giant.as_ref().unwrap().pose;
            landing |= pose == GiantPose::Land;
            // its landing played out, and what it crushed
            if landing && pose != GiantPose::Land && map.giants.crush.is_empty() {
                stood = Some(fight::feet(wyrm).floor().as_ivec3());
                break;
            }
        }
        let feet = stood.expect("it landed");
        let map = world.remove_resource::<ServerWorldMap>().unwrap();
        let leaf = |x: i32, z: i32| {
            leaves
                .clone()
                .any(|y| block_at(&map, IVec3::new(x, y, z)) == Some(BlockId::OakLeaves))
        };
        let around = (-3..=3).flat_map(|dx| (-3..=3).map(move |dz| (dx, dz)));
        assert!(
            around
                .clone()
                .all(|(dx, dz)| !leaf(feet.x + dx, feet.z + dz)),
            "no leaves where it stands, at {feet}"
        );
        let far = IVec3::new(feet.x.signum() * -60, 0, 90);
        assert!(leaf(far.x, far.z), "the trees far from it stand");
    }

    #[test]
    fn a_wyrm_hunting_a_player_lands_after_its_runs_whatever_its_size_amid_chunks_not_loaded() {
        for size in [40.0, 110.0] {
            let wide = 160;
            let mut map = world(20.0, BlockId::Stone, None);
            // as a server holds no chunk high over its players, nor one as high as a big wyrm
            // flies over the hills about them, nor one as far as it flies its runs
            map.chunks = ChunkMap::with_loaded_region(
                IVec3::new(-wide, -32, -wide),
                IVec3::new(wide - 1, 63, wide - 1),
            );
            for x in -wide..wide {
                for z in -wide..wide {
                    map.chunks
                        .set_block(IVec3::new(x, FLOOR, z), block(BlockId::Stone));
                }
            }
            let home = Vec3::new(0.5, (FLOOR + 1) as f32, 0.5);
            map.mobs = [(1, ServerMob::new_giant(MobKind::EmberWyrm, home, size))].into();
            map.players = [(1, player_at(1, Vec3::new(30.5, (FLOOR + 1) as f32, 0.5)))].into();
            let mut world = World::new();
            world.insert_resource(map);
            world.insert_resource(WorldRules::default());
            let mut landed = None;
            for tick in 0..4000 {
                world.run_system_once(giants_system).unwrap();
                let mut map = world.resource_mut::<ServerWorldMap>();
                // its prey lives on, whatever the breath does to it
                let player = map.players.get_mut(&1).unwrap();
                player.health = MAX_HEALTH;
                player.velocity = Vec3::ZERO;
                let wyrm = &map.mobs[&1];
                if wyrm.giant.as_ref().unwrap().pose == GiantPose::Land {
                    landed = Some((tick, fight::feet(wyrm)));
                    break;
                }
            }
            let (_, feet) = landed.unwrap_or_else(|| panic!("{size}: it never lands"));
            assert!(
                feet.y - ((FLOOR + 1) as f32) < size * 0.2,
                "{size}: it comes down to the ground: {feet}"
            );
        }
    }

    #[test]
    fn a_wyrm_dead_falls_out_of_the_sky_craters_the_ground_and_is_gone() {
        let mut map = world(20.0, BlockId::Dirt, None);
        let feet = Vec3::new(20.5, 40.0, 0.5);
        let mut wyrm = ServerMob::new_giant(MobKind::EmberWyrm, feet, 20.0);
        wyrm.damage = wyrm.max_health();
        map.mobs = [(1, wyrm)].into();
        let mut lowest = f32::MAX;
        let map = run_until(map, WorldRules::default(), 2000, |map| {
            if let Some(wyrm) = map.mobs.get(&1) {
                lowest = lowest.min(fight::feet(wyrm).y);
            }
            !map.mobs.contains_key(&1)
        });
        assert!(!map.mobs.contains_key(&1) && map.slain_mobs.contains(&1));
        assert!(
            (lowest - (FLOOR + 1) as f32).abs() < 1.0,
            "it reached the ground: {lowest}"
        );
        let crash = quakes(&map, QuakeKind::Crash);
        let at = crash.first().expect("it struck the ground").at;
        let crater = (-3..=3)
            .flat_map(|dx| (-3..=3).map(move |dz| IVec3::new(dx, 0, dz)))
            .filter(|off| block_at(&map, at.floor().as_ivec3().with_y(FLOOR) + *off).is_none())
            .count();
        assert!(crater > 0, "a crater where it struck");
    }

    #[test]
    fn giant_kill_fells_the_nearest_giant_standing_which_then_falls_as_one_slain() {
        let mut map = world(16.0, BlockId::Stone, None);
        let far = ServerMob::new_giant(MobKind::Behemoth, Vec3::new(120.5, 1.0, 0.5), 12.0);
        map.mobs.insert(2, far);
        map.players = [(1, player_at(1, Vec3::new(10.0, 2.0, 0.0)))].into();
        assert!(!fell(&mut map, 1).is_empty(), "answered");
        let dead = |map: &ServerWorldMap, id| {
            map.mobs
                .get(&id)
                .is_some_and(|mob| mob.damage >= mob.max_health())
        };
        assert!(dead(&map, 1), "the nearest falls");
        assert!(!dead(&map, 2), "the farther one stands");
        // the next nearest standing is the next one felled
        fell(&mut map, 1);
        assert!(dead(&map, 2));
        let map = run_until(map, WorldRules::default(), 4000, |map| map.mobs.is_empty());
        assert!(map.slain_mobs.contains(&1) && map.slain_mobs.contains(&2));
    }

    #[test]
    fn a_giant_that_fights_shows_its_bar_with_its_size_to_the_players_near_only() {
        let size = 48.0;
        let mut map = world(size, BlockId::Stone, None);
        let near = Vec3::new(10.0, 2.0, 0.0);
        let far = Vec3::new(10.0 + size * 4.0 + BAR_MARGIN, 2.0, 0.0);
        map.players = [(1, player_at(1, near)), (2, player_at(2, far))].into();
        assert!(tell(&mut map).is_empty(), "calm: no bar");
        map.mobs.get_mut(&1).unwrap().target = MobTarget::Player(1);
        let told = tell(&mut map);
        let [(1, ServerToClientMessage::BossBar(Some(bar)))] = told[..] else {
            panic!("the near player alone sees it: {told:?}");
        };
        assert_eq!((bar.kind, bar.size), (MobKind::Titan, Some(size as u16)));
        assert!(tell(&mut map).is_empty(), "told once");
        map.mobs.get_mut(&1).unwrap().target = MobTarget::None;
        let told = tell(&mut map);
        assert!(matches!(
            told[..],
            [(1, ServerToClientMessage::BossBar(None))]
        ));
    }
}
