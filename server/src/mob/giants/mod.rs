//! The giants (`docs/design/giants.md`): the Cairn Titan, the Ember Wyrm and the Stone Behemoth,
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
//! A giant is seen from far (`view_distance`), and is awake as long as a player sees it
//! (`mob::sleep`).

mod behemoth;
pub mod crush;
mod titan;
mod wyrm;

use std::f32::consts::{PI, TAU};
use std::ops::RangeInclusive;

use bevy::math::{EulerRot, IVec3, Quat, Vec2, Vec3, Vec3Swizzles};
use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use shared::features::FeatureCodec;
use shared::messages::{PlayerId, ServerToClientMessage};
use shared::world::giants::{self, Giant, GiantPose, Quake, QuakeKind};
use shared::world::{
    global_block_to_chunk_pos, ChunkMap, MobAction, MobKind, ServerMob, WorldRules,
};
use shared::CHUNK_SIZE;

use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

/// The farthest a giant is seen, and keeps awake, in chunks (`view_distance`).
pub const GIANT_VIEW_MAX: i32 = 48;

/// How far from a player a giant of `size` blocks is sent to it and kept awake, along x and z
/// in blocks, at any height: the player's render distance of `render_distance` chunks and the
/// giant's size, `GIANT_VIEW_MAX` chunks at most. A giant is seen above the horizon of the
/// chunks drawn.
pub fn view_distance(render_distance: i32, size: f32) -> f32 {
    let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
    ((render_distance.max(0) * CHUNK_SIZE) as f32 + size).min((GIANT_VIEW_MAX * CHUNK_SIZE) as f32)
}

/// What the giants leave to the rest of the world from one tick to the next: the quakes to send,
/// the cells to crush.
#[derive(Default)]
pub struct GiantWorld {
    /// The quakes since the last broadcast (`broadcast_quakes_system`).
    pub quakes: Vec<Quake>,
    pub crush: crush::Backlog,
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

/// A foot that came down, or a pair of them.
struct Footfall {
    /// Where each foot came down, on the ground under it.
    feet: Vec<Vec3>,
    /// The giant's size, its foot's radius and its knee, in blocks.
    size: f32,
    foot: f32,
    knee: f32,
    /// The box of its body, which goes through the trees.
    body: (Vec3, Vec3),
}

/// Walks, flies and turns the giants that are awake, then crushes what their feet came down on
/// (if the world's rule `giant_breaking` lets them) and keeps their quakes for the broadcast.
pub fn giants_system(mut world_map: ResMut<ServerWorldMap>, rules: Option<Res<WorldRules>>) {
    shared::perf_scope!("server.mobs.giants");
    let breaking = rules.as_deref().is_none_or(|rules| rules.giant_breaking);
    let map = world_map.as_mut();
    let mut footfalls = Vec::new();
    {
        let ServerWorldMap {
            mobs,
            chunks,
            changed_mobs,
            awake_mobs,
            ..
        } = &mut *map;
        let rng = &mut rand::thread_rng();
        awake_mobs.for_each_mut(mobs, |id, mob| {
            if mob.kind.is_giant()
                && step(mob, chunks, shared::WORLD_TICK_SECS, rng, &mut footfalls)
            {
                changed_mobs.insert(id);
            }
        });
    }
    for footfall in footfalls {
        let at = footfall.feet.iter().sum::<Vec3>() / footfall.feet.len().max(1) as f32;
        map.giants.quakes.push(Quake {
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
        ..
    } = map;
    giants
        .crush
        .run(chunks, |cell| portals.contains(&cell) || tnt.shielded(cell));
}

/// One tick of the giant `mob`: returns whether it moved, turned or changed its pose.
fn step(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    delta: f32,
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
    let before = (mob.position, mob.rotation, giant.pose, giant.poses);
    match mob.kind {
        MobKind::EmberWyrm => wyrm::fly(mob, &mut giant, chunks, delta),
        MobKind::Titan => walk(
            mob,
            &mut giant,
            chunks,
            delta,
            rng,
            &titan::WALKER,
            footfalls,
        ),
        MobKind::Behemoth => walk(
            mob,
            &mut giant,
            chunks,
            delta,
            rng,
            &behemoth::WALKER,
            footfalls,
        ),
        _ => {}
    }
    mob.action = match giant.pose {
        GiantPose::Walk | GiantPose::Charge | GiantPose::Fly => MobAction::Walk,
        _ => MobAction::Idle,
    };
    let changed = before != (mob.position, mob.rotation, giant.pose, giant.poses);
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

/// One tick of a walker: it stands out its pause or its roar, picks a goal, turns to it and
/// walks, its feet on the ground, a foot landing at each half of its stride.
fn walk(
    mob: &mut ServerMob,
    giant: &mut Giant,
    chunks: &ChunkMap,
    delta: f32,
    rng: &mut impl Rng,
    walker: &Walker,
    footfalls: &mut Vec<Footfall>,
) {
    let kind = mob.kind;
    let scale = giant.scale(kind);
    let size = giant.size;
    let mut feet = mob.position - Vec3::Y * mob.height / 2.0;
    let home = *giant.mind.home.get_or_insert(feet);
    let stride = kind.props().giant.map_or(1.0, |props| props.stride) * scale;
    let top = (feet.y + size / 2.0).ceil() as i32;
    let bottom = (feet.y - size).floor() as i32;
    let level = feet.y.floor() as i32;
    let ground_at = |at: Vec3| ground(chunks, at.xz(), (top, bottom), level);
    let settle = |mob: &mut ServerMob, feet: &mut Vec3, speed: f32| {
        // its feet follow the ground under its centre, eased
        if let Ground::At(floor) = ground_at(*feet) {
            let climb = CLIMB_SPEED.max(speed) * delta;
            feet.y += (floor as f32 - feet.y).clamp(-climb, climb);
        }
        mob.position = *feet + Vec3::Y * mob.height / 2.0;
    };

    // it stands out its pause or its roar
    if giant.mind.wait > 0 {
        giant.mind.wait -= 1;
        giant.mind.speed = 0.0;
        mob.velocity = Vec3::ZERO;
        if giant.mind.wait == 0 && giant.pose == GiantPose::Roar {
            giant.take_pose(GiantPose::Idle);
            giant.mind.wait = rng.gen_range(walker.pause_ticks.clone());
        }
        settle(mob, &mut feet, 0.0);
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
    let to = (goal - feet).xz();
    if to.length() < (stride / 2.0).max(2.0) || giant.mind.stuck > STUCK_TICKS {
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

    // it turns to its goal, slower the bigger, and walks slower while it turns
    let yaw = yaw_of(mob.rotation);
    let off = wrap(to.x.atan2(to.y) - yaw);
    let most = TURN_RATE / scale.sqrt() * delta;
    let yaw = yaw + off.clamp(-most, most);
    mob.rotation = Quat::from_rotation_y(yaw);
    let forward = Vec3::new(yaw.sin(), 0.0, yaw.cos());
    let speed = speed(kind, giant) * (1.0 - (off.abs() / PI).min(1.0) * 0.8);
    let next = feet + forward * speed * delta;

    // the ground ahead, a stride away: a rise of more than half its size, a drop of more than
    // its size or chunks not loaded turn it away
    let ahead = ground_at(feet + forward * stride);
    let blocked = match ahead {
        Ground::At(floor) => floor as f32 - feet.y > size / 2.0 || feet.y - floor as f32 > size,
        Ground::Unloaded | Ground::None => true,
    };
    if blocked || !matches!(ground_at(next), Ground::At(_)) {
        giant.mind.stuck += 1;
        giant.mind.speed = 0.0;
        mob.velocity = Vec3::ZERO;
        // a new goal beside, turning back
        if !matches!(ahead, Ground::Unloaded) && giant.mind.stuck % 20 == 1 {
            let away = yaw + PI + rng.gen_range(-PI / 2.0..PI / 2.0);
            let length = rng.gen_range(walker.goal.clone()) / 2.0;
            giant.mind.goal = Some(feet + Vec3::new(away.sin(), 0.0, away.cos()) * length);
        }
        giant.take_pose(GiantPose::Idle);
        settle(mob, &mut feet, 0.0);
        return;
    }

    let from = feet;
    feet.x = next.x;
    feet.z = next.z;
    settle(mob, &mut feet, speed);
    mob.velocity = (feet - from) / delta;
    giant.mind.speed = speed;
    giant.mind.stuck = giant.mind.stuck.saturating_sub(1);
    giant.take_pose(GiantPose::Walk);

    // a foot lands at each half of the cycle
    let gait = giant.mind.gait + speed * delta / stride;
    let (was, now) = ((giant.mind.gait * 2.0).floor(), (gait * 2.0).floor());
    giant.mind.gait = gait.rem_euclid(1.0);
    if now == was {
        return;
    }
    let half = (now as i64).rem_euclid(2) as usize;
    let rotation = mob.rotation;
    let landed = walker.landings[half]
        .iter()
        .map(|offset| {
            let at = feet + rotation * Vec3::new(offset.x, 0.0, offset.y) * scale;
            match ground_at(at) {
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

/// Sends each quake of the tick to the players within its reach (`Quake::reach`), in the
/// envelope of the features.
pub fn broadcast_quakes_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
) {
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
}
