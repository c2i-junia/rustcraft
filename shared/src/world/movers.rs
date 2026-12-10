//! The movers: blocks off the grid of the world, which glide along a path known in advance.
//!
//! A mover is a small grid of cells (`MoverCell`, each a block at a cell relative to the mover's
//! origin) whose origin follows a path of keys (`MoverKey`): the origin at a real-time tick of
//! the server (`RealtimeTick`, 60 a second), straight from one key to the next, still after the
//! last. Its cells may change at ticks given in advance (`Mover::cells`), and it may end at a
//! tick (`Mover::until`). Nothing of it is in the chunks: the blocks of the world stay where
//! they are, the mover's are drawn and collide where its path puts them.
//!
//! The whole path being known, the server sends a mover once (`MoversMessage`), and each
//! client computes where it is at any tick by itself: it draws it gliding at any frame rate, and
//! its prediction of its player meets it where the server does. Each input carries the tick the
//! server simulates it at (`PlayerFrameInput::sim_tick`); the movement asks the movers at that
//! tick, on both sides: a mover pushes the players its cells meet, carries those who stand on
//! it, and the client predicts both exactly (`players::pushing`). A change of a path or of the
//! cells is to be given for a tick far enough ahead (`MOVER_LEAD_TICKS`) that every client has
//! it before it predicts that tick.
//!
//! The movers live in `ChunkMap::movers`. The server tells the clients those that changed in a
//! tick, and those that went, and every mover to a player who joins; it forgets a mover a while
//! after it ended (`Movers::prune`).

use std::collections::BTreeSet;

use bevy::math::{bounding::Aabb3d, IVec3, Vec3, Vec3A};
use serde::{Deserialize, Serialize};

use crate::features::FeatureCodec;
use crate::world::{BlockHitbox, BlockId};

/// The number of a mover, given by the server.
pub type MoverId = u32;

/// How far ahead a change of a mover should be given, in real-time ticks: 250 ms, more than the
/// time a client simulates its player ahead of the server on any playable connection, so that
/// every client knows of the change before its prediction reaches its tick.
pub const MOVER_LEAD_TICKS: u64 = 15;
/// How long the server keeps a mover after it ended, in real-time ticks, before it forgets it:
/// the inputs simulated late still meet it as their clients predicted them.
pub const MOVER_KEPT_TICKS: u64 = 120;
/// How far from its own tick the server takes the tick a client says its input is simulated
/// at (`PlayerFrameInput::sim_tick`), either way: 100 ms. A client predicts it exactly but
/// across a stall; one that lies gains at most this much of a mover's path.
pub const MAX_SIM_TICK_DRIFT: u64 = 6;
/// The most movers a world holds at once.
pub const MAX_MOVERS: usize = 256;
/// The most cells a mover has at once.
pub const MAX_MOVER_CELLS: usize = 4096;

/// The tick the server simulates an input at, which said it is `claimed`, at its tick `now`:
/// the client's word within `MAX_SIM_TICK_DRIFT`, else `now`, from which the client stamps its
/// next inputs again, in the middle of the window (`OwnMotion::last_ack_tick`).
pub fn resolve_sim_tick(claimed: Option<u64>, now: u64) -> u64 {
    claimed
        .filter(|claimed| claimed.abs_diff(now) <= MAX_SIM_TICK_DRIFT)
        .unwrap_or(now)
}

/// The tick the server will simulate an input stamped `stamped` at, as its client reckons once
/// it learned where its inputs now fall (`now`: the tick of the input's number by the last
/// stamp the server refused, `PlayerTickInputsBuffer::sim_tick` on the client): its stamp if
/// the server will take it, else `now`, as `resolve_sim_tick`. The inputs sent before the client
/// learned of a refusal are refused as well: predicted again at this tick, they are corrected
/// once, not each in turn.
pub fn expected_sim_tick(stamped: Option<u64>, now: Option<u64>) -> Option<u64> {
    now.map(|now| resolve_sim_tick(stamped, now)).or(stamped)
}

/// A block of a mover, at a cell relative to the mover's origin.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoverCell {
    pub at: IVec3,
    pub block: BlockId,
}

/// Where a mover's origin is at a real-time tick of the server.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct MoverKey {
    pub tick: u64,
    pub origin: Vec3,
}

/// A mover: its path, its cells over time, and when it ends.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Mover {
    pub id: MoverId,
    /// The keys of its path, by tick, at least one. It is there from the first key's tick.
    pub path: Vec<MoverKey>,
    /// Its cells from each tick on, by tick; the first from its start.
    pub cells: Vec<(u64, Vec<MoverCell>)>,
    /// The tick it is gone from.
    pub until: Option<u64>,
}

impl Mover {
    /// A mover of `cells` along `path` (sorted here by tick), there for good.
    pub fn new(id: MoverId, cells: Vec<MoverCell>, mut path: Vec<MoverKey>) -> Self {
        path.sort_by_key(|key| key.tick);
        let start = path.first().map_or(0, |key| key.tick);
        Mover {
            id,
            path,
            cells: vec![(start, cells)],
            until: None,
        }
    }

    /// The tick it starts at.
    pub fn start(&self) -> u64 {
        self.path.first().map_or(u64::MAX, |key| key.tick)
    }

    /// Whether it is there at `tick`: from its start, before its end.
    pub fn present(&self, tick: f64) -> bool {
        tick >= self.start() as f64 && self.until.is_none_or(|until| tick < until as f64)
    }

    /// Where its origin is at `tick`, a fraction of a tick for the drawing: straight between
    /// the keys around it, at the first before it and at the last after it. The client and the
    /// server compute it alike, in the same operations.
    pub fn origin_at(&self, tick: f64) -> Vec3 {
        let Some(first) = self.path.first() else {
            return Vec3::ZERO;
        };
        if tick <= first.tick as f64 {
            return first.origin;
        }
        for pair in self.path.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if tick < b.tick as f64 {
                let t = ((tick - a.tick as f64) / (b.tick - a.tick) as f64) as f32;
                return a.origin + (b.origin - a.origin) * t;
            }
        }
        self.path.last().map_or(first.origin, |key| key.origin)
    }

    /// Its cells at `tick`: those of the last change at or before it.
    pub fn cells_at(&self, tick: f64) -> &[MoverCell] {
        self.cells
            .iter()
            .rev()
            .find(|(from, _)| *from as f64 <= tick)
            .or(self.cells.first())
            .map_or(&[], |(_, cells)| cells.as_slice())
    }

    /// The boxes of its cells that collide at `tick`, with its origin at `origin`.
    fn boxes(&self, tick: f64, origin: Vec3) -> impl Iterator<Item = Aabb3d> + '_ {
        let origin = Vec3A::from(origin);
        self.cells_at(tick).iter().filter_map(move |cell| {
            let corner = origin + cell.at.as_vec3a();
            match cell.block.get_hitbox() {
                BlockHitbox::FullBlock => Some(Aabb3d {
                    min: corner,
                    max: corner + Vec3A::ONE,
                }),
                BlockHitbox::Aabb(part) => Some(Aabb3d {
                    min: corner + part.min,
                    max: corner + part.max,
                }),
                BlockHitbox::None => None,
            }
        })
    }

    /// The boxes of its cells at `tick` that `hitbox` overlaps, where it is then.
    pub fn overlapping(&self, hitbox: &Aabb3d, tick: f64) -> Vec<Aabb3d> {
        if !self.present(tick) {
            return Vec::new();
        }
        self.boxes(tick, self.origin_at(tick))
            .filter(|cell| overlap(hitbox, cell) > 0.0)
            .collect()
    }

    /// How much of `hitbox` its cells fill at `tick`, in cubic blocks.
    pub fn overlap_volume(&self, hitbox: &Aabb3d, tick: f64) -> f32 {
        if !self.present(tick) {
            return 0.0;
        }
        self.boxes(tick, self.origin_at(tick))
            .map(|cell| overlap(hitbox, &cell))
            .sum()
    }
}

/// The volume `a` and `b` share, 0 for boxes that only touch.
fn overlap(a: &Aabb3d, b: &Aabb3d) -> f32 {
    (a.max.min(b.max) - a.min.max(b.min))
        .max(Vec3A::ZERO)
        .element_product()
}

/// The movers of a world, by id, and what changed of them since the server last told its clients.
#[derive(Debug, Clone, Default)]
pub struct Movers {
    movers: Vec<Mover>,
    changed: BTreeSet<MoverId>,
    gone: BTreeSet<MoverId>,
}

impl Movers {
    pub fn is_empty(&self) -> bool {
        self.movers.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Mover> {
        self.movers.iter()
    }

    pub fn get(&self, id: MoverId) -> Option<&Mover> {
        self.movers.iter().find(|mover| mover.id == id)
    }

    pub fn get_mut(&mut self, id: MoverId) -> Option<&mut Mover> {
        self.changed.insert(id);
        self.movers.iter_mut().find(|mover| mover.id == id)
    }

    /// Adds `mover`, or puts it in place of the one of its id.
    pub fn set(&mut self, mover: Mover) {
        self.changed.insert(mover.id);
        self.gone.remove(&mover.id);
        // by id, the same order on the server and its clients, which the pushes follow
        match self
            .movers
            .binary_search_by_key(&mover.id, |other| other.id)
        {
            Ok(at) => self.movers[at] = mover,
            Err(at) => self.movers.insert(at, mover),
        }
    }

    /// Takes the mover `id` away at once.
    pub fn remove(&mut self, id: MoverId) {
        let before = self.movers.len();
        self.movers.retain(|mover| mover.id != id);
        if self.movers.len() < before {
            self.changed.remove(&id);
            self.gone.insert(id);
        }
    }

    /// Forgets the movers that ended `MOVER_KEPT_TICKS` before `tick`.
    pub fn prune(&mut self, tick: u64) {
        let ended: Vec<MoverId> = self
            .movers
            .iter()
            .filter(|mover| {
                mover
                    .until
                    .is_some_and(|until| until.saturating_add(MOVER_KEPT_TICKS) <= tick)
            })
            .map(|mover| mover.id)
            .collect();
        for id in ended {
            self.remove(id);
        }
    }

    /// Applies what the server told (`MoversMessage`).
    pub fn apply(&mut self, message: MoversMessage) {
        match message {
            MoversMessage::All(mut movers) => {
                movers.sort_by_key(|mover| mover.id);
                self.movers = movers;
            }
            MoversMessage::Changed { set, gone } => {
                for mover in set {
                    self.set(mover);
                }
                for id in gone {
                    self.remove(id);
                }
            }
        }
        self.changed.clear();
        self.gone.clear();
    }

    /// What changed since the last call, for the clients; none when nothing did.
    pub fn take_changes(&mut self) -> Option<MoversMessage> {
        if self.changed.is_empty() && self.gone.is_empty() {
            return None;
        }
        let set = std::mem::take(&mut self.changed)
            .into_iter()
            .filter_map(|id| self.get(id).cloned())
            .collect();
        let gone = std::mem::take(&mut self.gone).into_iter().collect();
        Some(MoversMessage::Changed { set, gone })
    }

    /// Every mover, for a client that joins.
    pub fn all(&self) -> MoversMessage {
        MoversMessage::All(self.movers.clone())
    }

    /// Whether `hitbox` overlaps a cell of a mover at `tick`.
    pub fn overlaps(&self, hitbox: &Aabb3d, tick: u64) -> bool {
        self.overlap_volume(hitbox, tick) > 0.0
    }

    /// How much of `hitbox` the cells of the movers fill at `tick`, in cubic blocks.
    pub fn overlap_volume(&self, hitbox: &Aabb3d, tick: u64) -> f32 {
        self.movers
            .iter()
            .map(|mover| mover.overlap_volume(hitbox, tick as f64))
            .sum()
    }
}

/// What the server tells its clients of the movers, in the envelope of the features.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum MoversMessage {
    /// Every mover: to a client that joins.
    All(Vec<Mover>),
    /// The movers added or changed in a tick, and those gone.
    Changed { set: Vec<Mover>, gone: Vec<MoverId> },
}

impl FeatureCodec for MoversMessage {
    const FEATURE: &'static str = "rustcraft:movers";
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(id: MoverId) -> Mover {
        let cells = (0..4)
            .map(|x| MoverCell {
                at: IVec3::new(x, 0, 0),
                block: BlockId::Stone,
            })
            .collect();
        Mover::new(
            id,
            cells,
            vec![
                MoverKey {
                    tick: 100,
                    origin: Vec3::new(0.0, 0.0, -10.0),
                },
                MoverKey {
                    tick: 160,
                    origin: Vec3::new(0.0, 0.0, 0.0),
                },
            ],
        )
    }

    #[test]
    fn a_mover_glides_between_its_keys_and_waits_at_each_end() {
        let mover = wall(1);
        let z = |tick: f64| mover.origin_at(tick).z;
        assert_eq!(z(50.0), -10.0);
        assert!(z(100.0) < z(110.0) && z(110.0) < z(110.5) && z(110.5) < z(159.0));
        assert_eq!(z(160.0), 0.0);
        assert_eq!(z(500.0), 0.0);
        assert!(!mover.present(99.0) && mover.present(100.0));
    }

    #[test]
    fn a_box_meets_a_mover_only_where_its_path_puts_it_and_while_it_is_there() {
        let mut mover = wall(1);
        let at_the_end = Aabb3d::new(Vec3::new(1.5, 0.5, 0.5), Vec3::splat(0.4));
        assert!(mover.overlap_volume(&at_the_end, 160.0) > 0.0);
        assert_eq!(mover.overlap_volume(&at_the_end, 130.0), 0.0);
        mover.until = Some(150);
        assert_eq!(mover.overlap_volume(&at_the_end, 160.0), 0.0);
    }

    #[test]
    fn cells_change_at_their_tick() {
        let mut mover = wall(1);
        mover.cells.push((
            130,
            vec![MoverCell {
                at: IVec3::ZERO,
                block: BlockId::Stone,
            }],
        ));
        assert_eq!(mover.cells_at(129.0).len(), 4);
        assert_eq!(mover.cells_at(130.0).len(), 1);
    }

    #[test]
    fn the_changes_told_are_those_since_the_last_and_a_pruned_mover_is_told_gone() {
        let mut movers = Movers::default();
        movers.set(wall(1));
        movers.set(wall(2));
        let Some(MoversMessage::Changed { set, gone }) = movers.take_changes() else {
            panic!("changes");
        };
        assert_eq!((set.len(), gone.len()), (2, 0));
        assert!(movers.take_changes().is_none());
        movers.get_mut(1).unwrap().until = Some(200);
        movers.take_changes();
        movers.prune(200 + MOVER_KEPT_TICKS);
        assert!(movers.get(1).is_none() && movers.get(2).is_some());
        assert_eq!(
            movers.take_changes(),
            Some(MoversMessage::Changed {
                set: vec![],
                gone: vec![1]
            })
        );
        let mut client = Movers::default();
        client.apply(movers.all());
        assert_eq!(client.iter().count(), 1);
    }

    #[test]
    fn a_message_of_the_movers_goes_through_the_envelope_of_the_features() {
        let message = MoversMessage::All(vec![wall(7)]);
        let envelope = message.encode().unwrap();
        assert_eq!(MoversMessage::decode(&envelope).unwrap(), message);
    }
}
