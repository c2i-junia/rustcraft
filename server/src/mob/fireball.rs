//! The fireballs the mods launch (`mobs.launch-fireball`): a projectile of its own kind
//! (`MobKind::Fireball`), moved at every real-time tick after the arrows and the pearls, whose
//! motions every client draws on the timeline of the players, as those of an arrow. It flies
//! straight, never through a block, and bursts on the first block or player it meets (never its
//! owner as it leaves its hand, nor a player who takes no damage), or where it is once its time
//! is up. It breaks and hurts nothing itself: its mod reads where it burst (`mobs.fireball`) and
//! makes the blast of its rules.

use bevy::{
    math::{
        bounding::{Aabb3d, IntersectsVolume},
        Vec3,
    },
    prelude::{DetectChangesMut, Res, ResMut},
};
use shared::{
    messages::{mob::MobEnd, PlayerId},
    players::movement::is_terrain_loaded,
    world::{
        dropped_items::void_y, hostiles::is_prey, pearl::is_in_block, portal::Passer,
        FireballFlight, MobAction, MobId, MobKind, ServerMob,
    },
    REALTIME_TICK_SECS, WORLD_TICK_RATIO,
};

use crate::init::RealtimeTick;
use crate::world::data::ServerWorldMap;

/// Half the side of the box of a fireball, as `fireball` in `mobs.ron`.
pub const FIREBALL_HALF: f32 = 0.1875;
/// The real-time ticks its owner is safe from it as it leaves its hand: three of the world.
const OWNER_SAFE_TICKS: u32 = 3 * WORLD_TICK_RATIO as u32;
/// The longest a fireball flies, in ticks of the world: a minute.
pub const MAX_LIFE: u32 = 60 * shared::TICKS_PER_SECOND as u32;
/// The fastest a fireball flies, in blocks per second.
pub const MAX_SPEED: f32 = 120.0;
/// The longest step of a flight, in blocks, so that nothing is passed through.
const FLIGHT_STEP: f32 = 0.1;
/// The real-time ticks a burst is kept for its mod to read: a second.
const BURST_KEPT_TICKS: u32 = 60;

/// Where a fireball burst, kept for its mod to read (`ServerWorldMap::fireball_bursts`) for the
/// real-time ticks `left`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst {
    pub at: Vec3,
    pub left: u32,
}

/// What became of a fireball, as its mod reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FireballState {
    Flying(Vec3),
    Burst(Vec3),
}

/// Launches a fireball of `owner` centred at `at`, at `velocity` in blocks per second, which
/// bursts where it is after `life` ticks of the world at most. Its id.
///
/// Its mod launches it as its owner's input comes: it is flown ahead at once by its owner's
/// one-way delay (`fast_forward`), where its owner saw it, meeting the players as its owner saw
/// them on the way. One that burst on its way is no mob, its burst kept for its mod as any.
pub fn launch(
    map: &mut ServerWorldMap,
    owner: PlayerId,
    at: Vec3,
    velocity: Vec3,
    life: u32,
) -> MobId {
    let mut mob = ServerMob {
        velocity: velocity.clamp_length_max(MAX_SPEED),
        action: MobAction::Walk,
        rotation: facing(velocity),
        fireball: Some(FireballFlight {
            owner,
            ticks: 0,
            life: life.min(MAX_LIFE) * WORLD_TICK_RATIO as u32,
        }),
        ..ServerMob::new(MobKind::Fireball, at)
    };
    match fast_forward(&mut mob, map) {
        Step::Flying => super::add_mob(&mut map.mobs, &mut map.changed_mobs, mob),
        Step::Burst => {
            let id = super::create_new_mob_id();
            map.fireball_bursts.insert(
                id,
                Burst {
                    at: mob.position,
                    left: BURST_KEPT_TICKS,
                },
            );
            id
        }
        // gone at once, as it would have been at its first tick
        Step::Lost => super::create_new_mob_id(),
    }
}

/// Flies `fireball`, just launched, ahead by its owner's one-way delay
/// (`ShooterView::lead_secs`), in substeps of a real-time tick at most, each meeting the players
/// as its owner saw them then (`WorldHistory::seen_box`) and the blocks as they are, as
/// `arrow::fast_forward`. What the flight came to.
fn fast_forward(fireball: &mut ServerMob, map: &ServerWorldMap) -> Step {
    let Some(owner) = fireball.fireball.map(|flight| flight.owner) else {
        return Step::Lost;
    };
    let view = map.history.view_of(owner);
    if view.lead_secs <= 0.0 {
        return Step::Flying;
    }
    let substeps = (view.lead_secs / REALTIME_TICK_SECS).ceil().max(1.0) as u32;
    let secs = view.lead_secs / f64::from(substeps);
    let ticks_per_substep = secs / REALTIME_TICK_SECS;
    for substep in 1..=substeps {
        let seen = view
            .seen
            .map(|seen| seen + ticks_per_substep * f64::from(substep));
        match step_by(fireball, map, secs as f32, (seen, view.cap_ticks)) {
            Step::Flying => {}
            ended => return ended,
        }
    }
    Step::Flying
}

/// The fireball `id`: in flight, or burst for a second; none for another mob, or one gone.
pub fn state(map: &ServerWorldMap, id: MobId) -> Option<FireballState> {
    if let Some(burst) = map.fireball_bursts.get(&id) {
        return Some(FireballState::Burst(burst.at));
    }
    let mob = map.mobs.get(&id).filter(|mob| mob.fireball.is_some())?;
    Some(FireballState::Flying(mob.position))
}

/// Turns a fireball to face `velocity`, as its model is drawn: it tumbles about it.
fn facing(velocity: Vec3) -> bevy::math::Quat {
    let flat = Vec3::new(velocity.x, 0.0, velocity.z);
    if flat.length_squared() < 1e-6 {
        return bevy::math::Quat::IDENTITY;
    }
    bevy::math::Quat::from_rotation_y(f32::atan2(-flat.x, -flat.z))
}

/// One real-time tick of every fireball in flight, of the bursts kept.
pub fn fireball_system(mut world_map: ResMut<ServerWorldMap>, tick: Option<Res<RealtimeTick>>) {
    let tick = tick.map_or(0, |tick| tick.0);
    tick_fireballs(world_map.bypass_change_detection(), tick);
}

/// One real-time tick `tick` of every fireball in flight: each moves on, or bursts (kept for its
/// mod, the clients told where by the next broadcast) or is lost (fallen out of the world or of
/// the loaded chunks, its owner gone). The bursts kept age.
pub fn tick_fireballs(map: &mut ServerWorldMap, tick: u64) {
    map.fireball_bursts.retain(|_, burst| {
        burst.left = burst.left.saturating_sub(1);
        burst.left > 0
    });
    let ids = map
        .awake_mobs
        .ids_with_changed(&map.mobs, &map.changed_mobs, |mob| {
            mob.kind == MobKind::Fireball
        });
    for id in ids {
        let Some(mut fireball) = map.mobs.remove(&id) else {
            continue;
        };
        match step(&mut fireball, map) {
            Step::Flying => {
                map.changed_mobs.insert(id);
                map.moved_projectiles.insert(id);
                map.mobs.insert(id, fireball);
                continue;
            }
            Step::Burst => {
                map.fireball_bursts.insert(
                    id,
                    Burst {
                        at: fireball.position,
                        left: BURST_KEPT_TICKS,
                    },
                );
            }
            Step::Lost => {}
        }
        map.changed_mobs.remove(&id);
        map.moved_projectiles.remove(&id);
        // drawn on to where it burst
        map.mob_ends.insert(
            id,
            MobEnd {
                tick,
                at: fireball.position,
            },
        );
    }
}

/// What a tick of flight came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Flying,
    Burst,
    Lost,
}

/// One real-time tick of `fireball`.
fn step(fireball: &mut ServerMob, map: &ServerWorldMap) -> Step {
    step_by(fireball, map, REALTIME_TICK_SECS as f32, (None, 0.0))
}

/// A step of `secs` of `fireball`, a real-time tick at most, meeting the players at the time
/// `seen`, of the rewind's cap `cap_ticks` (`WorldHistory::seen_box`): at present, without.
fn step_by(
    fireball: &mut ServerMob,
    map: &ServerWorldMap,
    secs: f32,
    (seen, cap_ticks): (Option<f64>, f64),
) -> Step {
    let Some(mut flight) = fireball.fireball else {
        return Step::Lost;
    };
    if !fireball.position.is_finite()
        || !fireball.velocity.is_finite()
        || fireball.position.y < void_y(map.chunks.floor())
        || !is_terrain_loaded(fireball.position, &map.chunks)
        || !map.players.contains_key(&flight.owner)
    {
        return Step::Lost;
    }
    if flight.ticks >= flight.life {
        return Step::Burst;
    }
    flight.ticks += 1;
    fireball.fireball = Some(flight);
    let young = flight.ticks <= OWNER_SAFE_TICKS;
    let bodies: Vec<Aabb3d> = map
        .players
        .values()
        .filter(|player| is_prey(player) && !player.damage_immune)
        .filter(|player| !(young && player.id == flight.owner))
        .map(|player| map.history.seen_box(player, seen, cap_ticks))
        .collect();
    let half = Vec3::splat(FIREBALL_HALF);
    let start = fireball.position;
    let moved = fireball.velocity * secs;
    let steps = (moved.length() / FLIGHT_STEP).ceil().max(1.0) as u32;
    let mut before = start;
    for k in 1..=steps {
        let at = start + moved * (k as f32 / steps as f32);
        let passer = Passer::new(half, None);
        if let Some(passage) = map
            .chunks
            .portals()
            .pass(before, at, passer, fireball.velocity)
        {
            fireball.position = passage.position;
            fireball.velocity = passage.velocity;
            fireball.rotation = facing(passage.velocity);
            fireball.passes = fireball.passes.wrapping_add(1);
            return Step::Flying;
        }
        if bodies
            .iter()
            .any(|body| Aabb3d::new(at, half).intersects(body))
        {
            fireball.position = at;
            return Step::Burst;
        }
        if is_in_block(&map.chunks, at) {
            fireball.position = before;
            return Step::Burst;
        }
        before = at;
    }
    fireball.position = before;
    Step::Flying
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::IVec3;
    use bevy::prelude::Transform;
    use shared::players::Player;
    use shared::world::{BlockId, ChunkMap};

    /// A floor at y = 0, a wall across x = 12, the owner standing at x = 0.5.
    fn map() -> ServerWorldMap {
        let mut map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 31, 31)),
            ..Default::default()
        };
        map.chunks.fill_box(
            IVec3::new(-32, 0, -32),
            IVec3::new(31, 0, 31),
            BlockId::Stone,
        );
        map.chunks
            .fill_box(IVec3::new(12, 1, -5), IVec3::new(12, 6, 5), BlockId::Stone);
        let mut owner = Player::new(1, "owner".into(), Vec3::ZERO, Transform::default());
        owner.position = Vec3::new(0.5, 1.0 + owner.height / 2.0, 0.5);
        map.players.insert(1, owner);
        map
    }

    fn fly(map: &mut ServerWorldMap, id: MobId, ticks: u64) -> Option<FireballState> {
        for tick in 0..ticks {
            tick_fireballs(map, tick);
            if let Some(FireballState::Burst(at)) = state(map, id) {
                return Some(FireballState::Burst(at));
            }
        }
        state(map, id)
    }

    #[test]
    fn a_fireball_flies_straight_out_of_its_owner_and_bursts_against_a_wall() {
        let mut map = map();
        let eyes = map.players[&1].position + Vec3::Y * 0.6;
        let id = launch(&mut map, 1, eyes, Vec3::X * 18.0, 60);
        // through its owner as it leaves
        tick_fireballs(&mut map, 0);
        let Some(FireballState::Flying(at)) = state(&map, id) else {
            panic!("flies on");
        };
        assert!((at.y - eyes.y).abs() < 1e-5, "straight, no gravity");
        assert!(map.moved_projectiles.contains(&id), "sent at 60 Hz");
        let Some(FireballState::Burst(at)) = fly(&mut map, id, 120) else {
            panic!("burst");
        };
        // its centre a step short of the wall at most
        assert!((11.8..12.0).contains(&at.x), "against the wall: {at}");
        assert!(!map.mobs.contains_key(&id), "no longer a mob");
        assert_eq!(map.mob_ends[&id].at, at, "the clients draw it to there");
        assert!(
            map.chunks.get_block(IVec3::new(12, 2, 0)).is_some(),
            "breaks nothing"
        );
    }

    #[test]
    fn a_fireball_bursts_on_a_player_but_one_who_takes_no_damage() {
        let mut map = map();
        let mut foe = Player::new(2, "foe".into(), Vec3::ZERO, Transform::default());
        foe.position = Vec3::new(6.5, 1.0 + foe.height / 2.0, 0.5);
        map.players.insert(2, foe);
        let eyes = map.players[&1].position + Vec3::Y * 0.6;
        let id = launch(&mut map, 1, eyes, Vec3::X * 18.0, 60);
        let Some(FireballState::Burst(at)) = fly(&mut map, id, 120) else {
            panic!("burst");
        };
        assert!(at.x < 6.5, "on the foe: {at}");

        map.players.get_mut(&2).unwrap().damage_immune = true;
        let id = launch(&mut map, 1, eyes, Vec3::X * 18.0, 60);
        let Some(FireballState::Burst(at)) = fly(&mut map, id, 120) else {
            panic!("burst");
        };
        assert!(at.x > 11.0, "through the shielded foe, to the wall: {at}");
    }

    #[test]
    fn a_fireball_bursts_where_it_is_once_its_time_is_up_and_the_burst_is_kept_a_second() {
        let mut map = map();
        let eyes = map.players[&1].position + Vec3::Y * 0.6;
        // 10 ticks of the world at 6 blocks a second: 3 blocks
        let id = launch(&mut map, 1, eyes, Vec3::NEG_X * 6.0, 10);
        let Some(FireballState::Burst(at)) = fly(&mut map, id, 60) else {
            panic!("burst");
        };
        assert!((at.x - (eyes.x - 3.0)).abs() < 0.05, "{at}");
        for tick in 0..BURST_KEPT_TICKS as u64 {
            assert_eq!(state(&map, id), Some(FireballState::Burst(at)), "{tick}");
            tick_fireballs(&mut map, tick);
        }
        assert_eq!(state(&map, id), None, "forgotten");
    }

    #[test]
    fn a_fireball_whose_owner_left_or_that_falls_out_of_the_world_is_lost() {
        let mut map = map();
        let eyes = map.players[&1].position + Vec3::Y * 0.6;
        let id = launch(&mut map, 1, eyes, Vec3::X * 6.0, 60);
        map.players.remove(&1);
        tick_fireballs(&mut map, 0);
        assert_eq!(state(&map, id), None);
        assert!(map.mob_ends.contains_key(&id));
    }

    /// The real-time ticks the history of the strafer runs to: the present is the tick after.
    const LAST: u64 = 120;
    /// How fast the fireballs below fly, in blocks per second.
    const SPEED: f32 = 60.0;

    /// The tick a shooter of round trip `rtt` drew the others at: half its round trip and two
    /// ticks of interpolation behind the present.
    fn drawn_at(rtt: f64) -> f64 {
        (LAST + 1) as f64 - rtt / 2.0 * shared::REALTIME_TICKS_PER_SECOND as f64 - 2.0
    }

    /// A map where the player 2, thrown across the way of a fireball let fly along +x from the
    /// eyes of the owner, at x = 2.5, at 18 blocks a second, crosses it when the fireball of an
    /// owner of round trip `rtt` got there as that owner saw it; the history of the players
    /// kept up to `LAST`. The eyes of the owner.
    fn strafing(rtt: f64) -> (ServerWorldMap, Vec3) {
        let mut map = map();
        let eyes = map.players[&1].position + Vec3::Y * 0.6;
        let flight = (2.5 - eyes.x) / SPEED * shared::REALTIME_TICKS_PER_SECOND as f32;
        let crossing = drawn_at(rtt) + f64::from(flight);
        let z = |tick: f64| 0.5 + (0.3 * (tick - crossing)) as f32;
        let owner = map.players[&1].clone();
        let mut foe = Player::new(2, "foe".into(), Vec3::ZERO, Transform::default());
        foe.position = Vec3::new(2.5, 1.0 + foe.height / 2.0, 0.5);
        for tick in LAST - 25..=LAST {
            foe.position.z = z(tick as f64);
            map.history.record(tick, [&owner, &foe]);
        }
        foe.position.z = z((LAST + 1) as f64);
        map.players.insert(2, foe);
        (map, eyes)
    }

    fn note_view(map: &mut ServerWorldMap, rtt: Option<f64>) {
        map.history.note_view(
            1,
            crate::mob::rewind::ShooterView {
                seen: rtt.map(drawn_at),
                cap_ticks: crate::mob::rewind::rewind_cap_ticks(rtt, 0),
                lead_secs: crate::mob::rewind::fast_forward_secs(rtt),
            },
        );
    }

    #[test]
    fn a_fireball_of_a_lagged_owner_starts_its_one_way_delay_ahead() {
        for (rtt, lead) in [(0.1_f64, 0.05_f32), (0.15, 0.075), (0.5, 0.12)] {
            let mut map = map();
            let eyes = map.players[&1].position + Vec3::Y * 0.6;
            note_view(&mut map, Some(rtt));
            let id = launch(&mut map, 1, eyes, Vec3::NEG_X * 6.0, 60);
            let Some(FireballState::Flying(at)) = state(&map, id) else {
                panic!("flies on");
            };
            assert!((at.x - (eyes.x - 6.0 * lead)).abs() < 1e-3, "{rtt}: {at}");
            assert_eq!(
                map.mobs[&id].fireball.unwrap().ticks,
                (lead * 60.0).ceil() as u32
            );
        }
        // Without a round trip known, from the hand
        let mut map = map();
        let eyes = map.players[&1].position + Vec3::Y * 0.6;
        note_view(&mut map, None);
        let id = launch(&mut map, 1, eyes, Vec3::NEG_X * 6.0, 60);
        assert_eq!(state(&map, id), Some(FireballState::Flying(eyes)));
    }

    #[test]
    fn a_fireball_of_a_lagged_owner_bursts_on_a_player_where_its_owner_saw_it() {
        for rtt in [0.1, 0.15] {
            let (mut map, eyes) = strafing(rtt);
            let aside = map.players[&2].position.z - 0.5;
            assert!(
                aside > 0.4 + FIREBALL_HALF,
                "{rtt}: aside at present, {aside}"
            );
            note_view(&mut map, Some(rtt));
            let id = launch(&mut map, 1, eyes, Vec3::X * SPEED, 60);
            let Some(FireballState::Burst(at)) = state(&map, id) else {
                panic!("{rtt}: burst on its way");
            };
            assert!(at.x < 2.5, "{rtt}: on the foe, {at}");
            assert!(!map.mobs.contains_key(&id), "never a mob");
            assert!(!map.changed_mobs.contains(&id), "never sent");

            // Flown from the present, it passes behind the foe
            let (mut map, eyes) = strafing(rtt);
            note_view(&mut map, None);
            let id = launch(&mut map, 1, eyes, Vec3::X * SPEED, 60);
            let Some(FireballState::Burst(at)) = fly(&mut map, id, 60) else {
                panic!("{rtt}: burst");
            };
            assert!(at.x > 11.0, "{rtt}: on the wall, {at}");
        }
    }
}
