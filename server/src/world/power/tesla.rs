//! The Tesla coils on the server (`docs/rfcs/electricity.md`, "Using"): a coil charged whose
//! countdown is out (`PowerEffects::tesla_ready`) strikes the nearest hostile mob tamed by no one
//! within `TESLA_RANGE` of its top, in clear sight of it, for `TESLA_DAMAGE` and a small push,
//! spending its buffer; never a player, a villager, a tame animal, a boss nor a guardian. Struck or not, it looks
//! again a `TESLA_PERIOD_TICKS` later: at most once a second, against a list of the hostiles made
//! once a tick, and at most `MOST_LOOKS` coils a tick. The players within `ARC_REACH` are sent
//! the arc (`PowerMsg::Arc`).

use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use shared::features::FeatureCodec;
use shared::messages::ServerToClientMessage;
use shared::world::power::lines::clear_path;
use shared::world::power::PowerMsg;
use shared::world::{ChunkMap, MobId};

use crate::network::extensions::SendGameMessageExtension;
use crate::spells::hurt_mob;
use crate::world::data::ServerWorldMap;
use crate::world::signal::NO_SHOOTER;

/// How far from its top a coil strikes, in blocks.
pub const TESLA_RANGE: f32 = 8.0;
/// What a strike takes of a mob's health.
pub const TESLA_DAMAGE: u32 = 6;
/// The world ticks a coil waits after it looked for a mob, struck or not: a second.
pub const TESLA_PERIOD_TICKS: u16 = 20;
/// How far from a coil the players are sent its arcs, in blocks.
pub const ARC_REACH: f32 = 64.0;
/// How hard a strike pushes a mob away from the coil, in blocks a second.
const TESLA_PUSH: f32 = 3.0;
/// The most coils that look for a mob in a tick: the others are still ready the next.
pub const MOST_LOOKS: usize = 64;

/// Where the arcs of the coil at `coil` leave from: its top.
pub fn top(coil: IVec3) -> Vec3 {
    coil.as_vec3() + Vec3::new(0.5, 0.9, 0.5)
}

/// The mobs a coil may strike, by id: the hostile ones no player tamed, where they are; never a
/// boss nor the guardian of a structure.
pub fn targets(map: &ServerWorldMap) -> Vec<(MobId, Vec3)> {
    let mut targets: Vec<_> = map
        .mobs
        .iter()
        .filter(|(_, mob)| {
            let kind = mob.kind;
            kind.is_hostile() && !kind.is_boss() && !kind.is_guardian() && mob.owner.is_none()
        })
        .map(|(&id, mob)| (id, mob.position))
        .collect();
    targets.sort_by_key(|&(id, _)| id);
    targets
}

/// What the coil at `coil` strikes among `targets`: the nearest to its top within `TESLA_RANGE`
/// that it sees, and that is still `alive`.
pub fn target(
    world: &ChunkMap,
    coil: IVec3,
    targets: &[(MobId, Vec3)],
    alive: impl Fn(MobId) -> bool,
) -> Option<(MobId, Vec3)> {
    let from = top(coil);
    let mut near: Vec<(f32, MobId, Vec3)> = targets
        .iter()
        .map(|&(id, at)| (from.distance(at), id, at))
        .filter(|&(distance, id, _)| distance <= TESLA_RANGE && alive(id))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    near.into_iter()
        .find(|&(_, _, at)| clear_path(world, from, at, |cell| cell == coil))
        .map(|(_, id, at)| (id, at))
}

/// The coil at `coil`, ready, looks for a mob among `targets` and strikes it: the mob hurt and
/// pushed away, the buffer spent, the arc sent. Struck or not, it looks again a
/// `TESLA_PERIOD_TICKS` later. Whether it struck.
pub fn zap(
    map: &mut ServerWorldMap,
    server: &mut RenetServer,
    coil: IVec3,
    targets: &[(MobId, Vec3)],
    rng: &mut impl Rng,
) -> bool {
    let Some(cell) = map.chunks.power_cell_mut(coil) else {
        return false;
    };
    cell.timer = TESLA_PERIOD_TICKS;
    // one a strike of this tick killed is no target any more
    let alive = |id: MobId| map.mobs.contains_key(&id);
    let Some((id, at)) = target(&map.chunks, coil, targets, alive) else {
        return false;
    };
    if let Some(cell) = map.chunks.power_cell_mut(coil) {
        cell.energy = 0;
    }
    let from = top(coil);
    let away = (at - from).with_y(0.0).normalize_or_zero();
    hurt_mob(map, id, NO_SHOOTER, TESLA_DAMAGE, away * TESLA_PUSH, rng);
    match (PowerMsg::Arc { from, to: at }).encode() {
        Ok(msg) => {
            for player in map.players.values() {
                if player.position.distance(from) <= ARC_REACH {
                    server
                        .send_game_message(player.id, ServerToClientMessage::Feature(msg.clone()));
                }
            }
        }
        Err(err) => error!("{err}"),
    }
    true
}
