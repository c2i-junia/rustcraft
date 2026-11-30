//! The signal, simulated by the server only (`shared::world::signal`): the blocks it changes reach
//! the clients as block updates, and are saved with their chunks. This system feeds the
//! simulation with what changed in the tick (blocks, chests, chunks loaded, who stands where and
//! the light of the day) and acts upon what it did: the items of the blocks that broke, what the
//! ejectors threw, and the players and mobs a ram lifted.

use bevy::prelude::*;
use rand::Rng;
use shared::{
    players::{blocks::BrokenBlock, bow::BowShot},
    world::{
        signal::{daylight, Ejection, SignalContext, SignalEffects, SignalSim},
        DroppedItem, ServerMob,
    },
};

use super::data::ServerWorldMap;
use crate::init::ServerTime;

/// The simulation of the signal of the world being played.
#[derive(Resource, Default)]
pub struct Signal {
    pub sim: SignalSim,
}

/// How fast an ejector throws an item, in blocks per second.
const EJECT_SPEED: f32 = 4.0;
/// How hard an ejector shoots an arrow, as a bow drawn this far.
const EJECTED_ARROW_POWER: f32 = 0.8;
/// The damage of an arrow an ejector shoots.
const EJECTED_ARROW_DAMAGE: u32 = 4;
/// The shooter of an arrow no player shot.
pub const NO_SHOOTER: u64 = u64::MAX;

/// A tick of the signal: once the players, the fires and the liquids have changed the blocks of
/// the tick.
pub fn signal_system(
    mut signal: ResMut<Signal>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
) {
    let map = &mut *world_map;
    let signal = &mut *signal;
    let chunks = &mut map.chunks;
    // A world just loaded: its chunks loaded so far are looked at, those to come as they come
    if !chunks.keeps_loaded_chunks() {
        signal.sim = SignalSim::default();
        chunks.keep_loaded_chunks();
        let mut loaded: Vec<IVec3> = chunks.chunk_positions().collect();
        loaded.sort_by_key(|c| (c.x, c.y, c.z));
        for chunk_pos in loaded {
            signal.sim.load_chunk(chunks, chunk_pos);
        }
    }
    for chunk_pos in chunks.take_loaded_chunks() {
        signal.sim.load_chunk(chunks, chunk_pos);
    }
    // In a fixed order, for the order of the evaluations not to depend on a hash
    let mut changed: Vec<IVec3> = chunks.changed_blocks().collect();
    changed.sort_by_key(|pos| (pos.x, pos.y, pos.z));
    for pos in changed {
        signal.sim.notify(chunks, pos);
    }
    let mut containers: Vec<IVec3> = chunks.changed_containers().collect();
    containers.sort_by_key(|pos| (pos.x, pos.y, pos.z));
    for pos in containers {
        signal.sim.notify_container(chunks, pos);
    }

    let mut feet: Vec<Vec3> = map
        .players
        .values()
        .map(|player| player.position - Vec3::Y * player.height / 2.0)
        .collect();
    feet.extend(
        map.mobs
            .values()
            .map(|mob| mob.position - Vec3::Y * mob.kind.size().y / 2.0),
    );
    feet.extend(map.dropped_items.positions());
    let context = SignalContext {
        feet,
        daylight: daylight(time.0),
    };
    let effects = signal.sim.step(chunks, &context);
    apply_effects(map, effects);
}

/// Drops the items of the blocks that broke, throws what the ejectors threw, and carries what
/// stood where a ram pushed a block.
fn apply_effects(map: &mut ServerWorldMap, effects: SignalEffects) {
    let mut rng = rand::thread_rng();
    for (position, block) in effects.broken {
        let broken = BrokenBlock {
            position,
            block,
            contents: None,
            furnace: None,
            harvested: true,
        };
        map.dropped_items.drop_block_items(&broken, &mut rng);
    }
    for ejection in effects.ejected {
        eject(map, ejection, &mut rng);
    }
    for (cell, step) in effects.pushed {
        let inside = |centre: Vec3, half: Vec3| {
            let low = centre - half;
            let high = centre + half;
            let (min, max) = (cell.as_vec3(), cell.as_vec3() + Vec3::ONE);
            low.cmplt(max).all() && high.cmpgt(min).all()
        };
        for player in map.players.values_mut() {
            let half = Vec3::new(player.width, player.height, player.width) / 2.0;
            if inside(player.position, half) {
                let mut moved = player.movement_state();
                moved.position += step.as_vec3();
                player.set_movement_state(moved);
            }
        }
        for (id, mob) in map.mobs.iter_mut() {
            if inside(mob.position, mob.kind.size() / 2.0) {
                mob.position += step.as_vec3();
                map.changed_mobs.insert(*id);
            }
        }
    }
}

/// Throws `ejection` out of its ejector: an arrow is shot, any other item flies.
fn eject(map: &mut ServerWorldMap, ejection: Ejection, rng: &mut impl Rng) {
    let toward = ejection.toward.as_vec3();
    // a little off its line, as Minecraft's dispenser
    let spread = Vec3::new(
        rng.gen_range(-0.1..0.1),
        rng.gen_range(0.0..0.15),
        rng.gen_range(-0.1..0.1),
    );
    if ejection.shot {
        let shot = BowShot {
            power: EJECTED_ARROW_POWER,
            damage: EJECTED_ARROW_DAMAGE,
            recoverable: true,
            ammo: ejection.stack.item_id,
            pierce: 0,
            ammo_type: ejection.stack.item_type,
            flame: 0,
        };
        let arrow: ServerMob = crate::mob::arrow::arrow(
            NO_SHOOTER,
            ejection.from + Vec3::Y * crate::mob::arrow::BELOW_EYES,
            toward + spread,
            shot,
        );
        crate::mob::add_mob(&mut map.mobs, &mut map.changed_mobs, arrow);
        return;
    }
    map.dropped_items.spawn(DroppedItem::new(
        ejection.stack,
        ejection.from,
        (toward + spread) * EJECT_SPEED,
    ));
}
