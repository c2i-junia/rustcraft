//! The movers of the mods (`movers` of the mod API, `shared::world::movers`): a mod spawns
//! them in the world, changes their paths and their cells ahead of time, and reads the players
//! they squeezed. A mod touches only the movers it spawned.

use shared::content::content;
use shared::world::movers::{
    Mover, MoverCell, MoverKey, MAX_MOVERS, MAX_MOVER_CELLS, MOVER_KEPT_TICKS, MOVER_LEAD_TICKS,
};
use shared::world::{BlockId, MoverId};

use super::host::{ivec, point, wit_vec3};
use super::runtime::rustcraft::modapi::movers::{self, MoverCell as WitCell, MoverKey as WitKey};
use super::runtime::rustcraft::modapi::types::Vec3 as WitVec3;
use super::runtime::HostState;

/// The keys of a path a mod gives at most.
pub const MAX_PATH_KEYS: usize = 64;
/// How far from its origin a cell of a mover may be, in blocks.
pub const MAX_CELL_REACH: i32 = 64;

/// The cells a mod gave; none when one is out of reach or of no block, or there are too many.
fn cells(cells: Vec<WitCell>) -> Option<Vec<MoverCell>> {
    if cells.len() > MAX_MOVER_CELLS {
        return None;
    }
    let blocks = content().blocks.len();
    cells
        .into_iter()
        .map(|cell| {
            let at = ivec(cell.at);
            let near = at.abs().max_element() <= MAX_CELL_REACH;
            (near && usize::from(cell.block) < blocks).then(|| MoverCell {
                at,
                block: BlockId::from_index(cell.block),
            })
        })
        .collect()
}

/// The path a mod gave, by tick; none when it is empty or too long, or a key is out of the
/// world.
fn path(keys: Vec<WitKey>) -> Option<Vec<MoverKey>> {
    if keys.is_empty() || keys.len() > MAX_PATH_KEYS {
        return None;
    }
    let mut path: Vec<MoverKey> = keys
        .into_iter()
        .map(|key| {
            point(key.origin).map(|origin| MoverKey {
                tick: key.tick,
                origin,
            })
        })
        .collect::<Option<_>>()?;
    path.sort_by_key(|key| key.tick);
    Some(path)
}

impl HostState {
    /// The mover `id`, when it is the mod's.
    fn own_mover(&mut self, id: MoverId) -> Option<&mut Mover> {
        if !self.movers.contains(&id) {
            return None;
        }
        self.world.chunks.movers_mut().get_mut(id)
    }
}

impl movers::Host for HostState {
    fn clock(&mut self) -> u64 {
        self.world.realtime
    }

    fn lead(&mut self) -> u64 {
        MOVER_LEAD_TICKS
    }

    fn spawn(&mut self, cells_given: Vec<WitCell>, keys: Vec<WitKey>) -> Option<MoverId> {
        let (cells, path) = (cells(cells_given)?, path(keys)?);
        if self.world.chunks.movers().iter().count() >= MAX_MOVERS {
            return None;
        }
        // never the number of one gone, which some mod may still hold
        self.world.next_mover += 1;
        let id = self.world.next_mover;
        self.world
            .chunks
            .movers_mut()
            .set(Mover::new(id, cells, path));
        self.movers.insert(id);
        Some(id)
    }

    fn set_path(&mut self, id: MoverId, keys: Vec<WitKey>) -> bool {
        let Some(path) = path(keys) else {
            return false;
        };
        let forgotten = self.world.realtime.saturating_sub(MOVER_KEPT_TICKS);
        let Some(mover) = self.own_mover(id) else {
            return false;
        };
        let from = path[0].tick;
        mover.path.retain(|key| key.tick < from);
        // the keys long past but the last of them go, for a path set again and again
        let past = mover.path.iter().filter(|key| key.tick < forgotten).count();
        mover.path.drain(..past.saturating_sub(1));
        mover.path.extend(path);
        true
    }

    fn set_cells(&mut self, id: MoverId, from: u64, given: Vec<WitCell>) -> bool {
        let Some(cells) = cells(given) else {
            return false;
        };
        let forgotten = self.world.realtime.saturating_sub(MOVER_KEPT_TICKS);
        let Some(mover) = self.own_mover(id) else {
            return false;
        };
        mover.cells.retain(|(tick, _)| *tick < from);
        let past = mover
            .cells
            .iter()
            .filter(|(tick, _)| *tick < forgotten)
            .count();
        mover.cells.drain(..past.saturating_sub(1));
        mover.cells.push((from, cells));
        true
    }

    fn remove(&mut self, id: MoverId, at: u64) -> bool {
        let now = self.world.realtime;
        let Some(mover) = self.own_mover(id) else {
            return false;
        };
        mover.until = Some(at.max(now));
        true
    }

    fn position(&mut self, id: MoverId, tick: u64) -> Option<WitVec3> {
        if !self.movers.contains(&id) {
            return None;
        }
        let mover = self.world.chunks.movers().get(id)?;
        Some(wit_vec3(mover.origin_at(tick as f64)))
    }

    fn squeezed(&mut self, since: u64) -> Vec<movers::Squeeze> {
        self.world
            .squeezes
            .iter()
            .filter(|squeeze| squeeze.tick >= since && self.movers.contains(&squeeze.mover))
            .map(|squeeze| movers::Squeeze {
                tick: squeeze.tick,
                player: squeeze.player,
                mover: squeeze.mover,
            })
            .collect()
    }
}
