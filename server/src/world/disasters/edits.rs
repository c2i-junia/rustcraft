//! The edit stream: every block a disaster changes goes through it, under a budget for the
//! whole world per world tick, nearest to the players first, so that the clients get the
//! changes in small messages and nothing waits behind them, however much a disaster wrecks.

use bevy::math::{IVec3, Vec3};
use bevy::platform::collections::HashMap;
use rand::Rng;
use serde::{Deserialize, Serialize};
use shared::players::blocks::BrokenBlock;
use shared::world::{global_block_to_chunk_pos, BlockData, BlockDirection, BlockId, WorldRules};

use crate::world::data::ServerWorldMap;

/// The most edits applied in a world tick, for every disaster together.
pub const BUDGET: usize = 600;
/// The most edits waiting: beyond, the farthest are given up.
const MOST_PENDING: usize = 80_000;

/// A change a disaster asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edit {
    /// The block to put, `None` to break what is there.
    pub to: Option<BlockData>,
    /// Applied only if the cell still holds this block (`Some(None)`: only if it is empty).
    pub only_if: Option<Option<BlockId>>,
    /// Whether what is broken drops its item (what a chest held drops in any case).
    pub drops: bool,
    /// Whether it may change what a blast never breaks: liquids, obsidian (not bedrock), and
    /// whatever `WorldRules::blast_breaking` off keeps. The settling of a disaster (lava
    /// cooling, the sea refilled) and the cone that grows are forced; the tearing is not.
    pub forced: bool,
}

impl Edit {
    pub fn break_block(drops: bool) -> Self {
        Self {
            to: None,
            only_if: None,
            drops,
            forced: false,
        }
    }

    pub fn put(id: BlockId) -> Self {
        Self {
            to: Some(BlockData::new(id, BlockDirection::Front)),
            only_if: None,
            drops: false,
            forced: false,
        }
    }

    pub fn put_block(block: BlockData) -> Self {
        Self {
            to: Some(block),
            ..Self::put(block.id)
        }
    }

    pub fn only_if(self, block: Option<BlockId>) -> Self {
        Self {
            only_if: Some(block),
            ..self
        }
    }

    pub fn forced(self) -> Self {
        Self {
            forced: true,
            ..self
        }
    }
}

/// A run of cells straight up from `base`, `height` of them, to set to `to` when a disaster
/// settles: lava cooled to basalt, sea refilled. Saved with the record of the disasters
/// (`record`), so that a restart settles them too.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    pub base: IVec3,
    pub height: u16,
    pub to: Option<BlockId>,
    /// Only cells that hold this block are changed (`None`: only empty cells).
    pub only_if: Option<BlockId>,
}

impl Patch {
    /// Whether every chunk it touches is loaded.
    pub fn loaded(&self, map: &ServerWorldMap) -> bool {
        let top = self.base + IVec3::Y * i32::from(self.height.saturating_sub(1));
        map.chunks
            .is_chunk_loaded(global_block_to_chunk_pos(&self.base))
            && map.chunks.is_chunk_loaded(global_block_to_chunk_pos(&top))
    }

    pub fn edits(&self) -> impl Iterator<Item = (IVec3, Edit)> + '_ {
        (0..i32::from(self.height)).map(move |up| {
            let edit = Edit {
                to: self.to.map(|id| BlockData::new(id, BlockDirection::Front)),
                only_if: Some(self.only_if),
                drops: false,
                forced: true,
            };
            (self.base + IVec3::Y * up, edit)
        })
    }
}

/// The edits waiting, by cell: a later edit of a cell replaces the earlier one.
#[derive(Debug, Default)]
pub struct EditStream {
    pending: HashMap<IVec3, Edit>,
}

impl EditStream {
    pub fn push(&mut self, pos: IVec3, edit: Edit) {
        self.pending.insert(pos, edit);
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// The cells waiting to be broken.
    #[cfg(test)]
    pub fn torn(&self) -> Vec<IVec3> {
        self.pending
            .iter()
            .filter(|(_, edit)| edit.to.is_none())
            .map(|(&pos, _)| pos)
            .collect()
    }

    /// Applies `edit` at `pos` at once, outside the budget, in place of the edit of the cell
    /// that waits: the cooling of a settled eruption, which leaves the flow no tick to spread
    /// its lava.
    pub fn apply_now(
        &mut self,
        map: &mut ServerWorldMap,
        rules: &WorldRules,
        pos: IVec3,
        edit: Edit,
        rng: &mut impl Rng,
    ) {
        self.pending.remove(&pos);
        apply_edit(map, rules, pos, edit, rng);
    }

    /// Applies at most `budget` edits, those nearest to a player first, and gives up the
    /// farthest beyond `MOST_PENDING`. Returns how many changed a block.
    pub fn apply(
        &mut self,
        map: &mut ServerWorldMap,
        rules: &WorldRules,
        budget: usize,
        rng: &mut impl Rng,
    ) -> usize {
        if self.pending.is_empty() {
            return 0;
        }
        let players: Vec<Vec3> = map.players.values().map(|player| player.position).collect();
        let distance = |pos: IVec3| -> f32 {
            let centre = pos.as_vec3();
            players
                .iter()
                .map(|player| player.distance_squared(centre))
                .fold(f32::INFINITY, f32::min)
        };
        let mut order: Vec<(f32, IVec3)> = self
            .pending
            .keys()
            .map(|&pos| (distance(pos), pos))
            .collect();
        let take = budget.min(order.len());
        if take < order.len() {
            order.select_nth_unstable_by(take, |a, b| a.0.total_cmp(&b.0));
        }
        let mut changed = 0;
        let mut broke = false;
        for &(_, pos) in &order[..take] {
            let Some(edit) = self.pending.remove(&pos) else {
                continue;
            };
            match apply_edit(map, rules, pos, edit, rng) {
                Applied::Nothing => {}
                Applied::Placed => changed += 1,
                Applied::Broke => {
                    changed += 1;
                    broke = true;
                }
            }
        }
        if self.pending.len() > MOST_PENDING {
            let mut rest: Vec<(f32, IVec3)> = self
                .pending
                .keys()
                .map(|&pos| (distance(pos), pos))
                .collect();
            rest.select_nth_unstable_by(MOST_PENDING, |a, b| a.0.total_cmp(&b.0));
            for &(_, pos) in &rest[MOST_PENDING..] {
                self.pending.remove(&pos);
            }
        }
        if broke {
            crate::world::portals::remove_unfit_portals(&mut map.chunks);
        }
        changed
    }
}

enum Applied {
    Nothing,
    Placed,
    Broke,
}

/// Applies one edit as a blast would break and a player would place: nothing in a chunk not
/// loaded, nothing a blast spares unless forced, what a chest or a furnace held dropped.
fn apply_edit(
    map: &mut ServerWorldMap,
    rules: &WorldRules,
    pos: IVec3,
    edit: Edit,
    rng: &mut impl Rng,
) -> Applied {
    if !map.chunks.is_chunk_loaded(global_block_to_chunk_pos(&pos)) {
        return Applied::Nothing;
    }
    let current = map.chunks.get_block(pos).copied();
    if let Some(expected) = edit.only_if {
        if current.map(|block| block.id) != expected {
            return Applied::Nothing;
        }
    }
    if let Some(block) = current {
        if block.id == BlockId::Bedrock {
            return Applied::Nothing;
        }
        // a replaceable block (grass, flowers, snow) gives way to anything
        let spared = block.id.blast_resistance().is_none() || !rules.blast_breaking;
        if spared && !edit.forced && !block.id.is_replaceable() {
            return Applied::Nothing;
        }
    }
    match edit.to {
        None => {
            let Some(block) = current else {
                return Applied::Nothing;
            };
            let contents = map.chunks.take_container(pos);
            let furnace = map.chunks.take_furnace(pos);
            map.chunks.remove_block(pos);
            if edit.drops || contents.is_some() || furnace.is_some() {
                let broken = BrokenBlock {
                    position: pos,
                    block: block.id,
                    contents,
                    furnace,
                    harvested: edit.drops,
                };
                map.dropped_items.drop_block_items(&broken, rng);
            }
            Applied::Broke
        }
        Some(to) => {
            if current == Some(to) {
                return Applied::Nothing;
            }
            if let Some(block) = current {
                let contents = map.chunks.take_container(pos);
                let furnace = map.chunks.take_furnace(pos);
                if contents.is_some() || furnace.is_some() {
                    let broken = BrokenBlock {
                        position: pos,
                        block: block.id,
                        contents,
                        furnace,
                        harvested: false,
                    };
                    map.dropped_items.drop_block_items(&broken, rng);
                }
            }
            map.chunks.set_block(pos, to);
            if current.is_some() {
                Applied::Broke
            } else {
                Applied::Placed
            }
        }
    }
}
