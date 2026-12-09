//! The block edits the client predicted and the server has not settled yet
//! (`docs/design/netcode-v2.md`, §5): the ledger of the cells its own player changed, and of the
//! cracks it is laying.
//!
//! A block the client breaks or places is changed at once (`player::interactions`), and the
//! input whose prediction changed it names its cell (`PlayerFrameInput::predicted_block`): the
//! server restates that cell once it simulated the input, whatever it did there, accepted or
//! refused. The block updates tell the last input of the player the server simulated
//! (`BlockUpdates::ack_input_seq`). An update of a cell the client predicted an edit in, made
//! before the server simulated that edit, is stale: it is held, never drawn (no block comes back
//! for a frame, none is resurrected). Once the updates acknowledge the input of the edit, the
//! cell is settled: the server's word on it, held or come with them, is applied. A refused edit
//! is so undone within a round trip, and no ghost block outlives its acknowledgement. One the
//! server never restated (its input lost and made up) is given up after `GIVE_UP_SEQS`.
//!
//! The cracks are an overlay of the blocks (`shared::world::mining`): the client predicts those
//! of its own player, and takes the server's for the others'. A crack of its own player that the
//! server sends while the player still hits that block is older than the one predicted: it is
//! dropped (the cracks never step back), and so is any crack of a cell with an edit pending.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::messages::{BlockCrack, BlockUpdate, PlayerId};
use shared::world::ChunkMap;

/// How long after its last hit a block stays the local player's own to crack, in inputs (one a
/// fixed step): half a second, as long as the server waits before it mends a crack
/// (`server::world::cracks`). The cracks the server sends of it meanwhile are older than the
/// client's.
pub const LIVE_CRACK_SEQS: u32 = 30;
/// How many inputs after its own one the server acknowledged an edit is given up on, when the
/// server never restated its cell: two seconds.
pub const GIVE_UP_SEQS: u32 = 120;

/// An edit predicted in a cell: the last input whose prediction changed it, and the server's
/// latest word on the cell held back meanwhile, if any.
#[derive(Clone, Debug, PartialEq)]
struct PendingEdit {
    seq: u32,
    held: Option<BlockUpdate>,
}

/// The ledger of the edits predicted and not settled yet, by cell, and of the blocks the local
/// player hits, by cell, with its last input that hit each.
#[derive(Resource, Default, Debug)]
pub struct BlockPredictionLedger {
    pending: HashMap<IVec3, PendingEdit>,
    hits: HashMap<IVec3, u32>,
    /// Whether a settled cell took back a block the player's box was in or on: the replay of
    /// its moves is to run again on the world as it is (`player::update`).
    reconcile: bool,
}

impl BlockPredictionLedger {
    /// Notes that the prediction of the input `seq` changed the block of `position`.
    pub fn predict(&mut self, position: IVec3, seq: u32) {
        let edit = self
            .pending
            .entry(position)
            .or_insert(PendingEdit { seq, held: None });
        edit.seq = edit.seq.max(seq);
    }

    /// Notes that the local player hit the block of `position` in the input `seq`.
    pub fn hit(&mut self, position: IVec3, seq: u32) {
        let last = self.hits.entry(position).or_insert(seq);
        *last = (*last).max(seq);
    }

    /// Whether an edit of `position` is predicted and not settled yet.
    pub fn is_pending(&self, position: IVec3) -> bool {
        self.pending.contains_key(&position)
    }

    /// The updates of a batch acknowledging the input `ack` of the local player, in the order to
    /// apply them: first the server's word held on the cells this batch settles (older than the
    /// batch), then the batch's own, but those of a cell whose edit is still ahead of `ack`,
    /// which are held. `near` is the box the local player's moves were predicted in: a settled
    /// cell whose block changes there asks for the moves to be replayed (`take_reconcile`).
    pub fn arrive(
        &mut self,
        ack: u32,
        updates: Vec<BlockUpdate>,
        blocks: &ChunkMap,
        near: Option<bevy::math::bounding::Aabb3d>,
    ) -> Vec<BlockUpdate> {
        let mut out = Vec::new();
        let mut settled = Vec::new();
        self.pending.retain(|&position, edit| {
            if edit.seq > ack {
                return true;
            }
            settled.push(position);
            out.extend(edit.held.take());
            false
        });
        for update in updates {
            match self.pending.get_mut(&update.position) {
                Some(edit) => edit.held = Some(update),
                None => out.push(update),
            }
        }
        if let Some(near) = near {
            use bevy::math::bounding::IntersectsVolume;
            let touches = |position: IVec3| {
                let cell = bevy::math::bounding::Aabb3d::new(
                    position.as_vec3() + Vec3::splat(0.5),
                    Vec3::splat(0.5),
                );
                cell.intersects(&near)
            };
            let changes =
                |update: &BlockUpdate| blocks.get_block(update.position).copied() != update.block;
            self.reconcile |= out.iter().any(|update| {
                settled.contains(&update.position) && touches(update.position) && changes(update)
            });
        }
        out
    }

    /// Gives up on the edits the server acknowledged `GIVE_UP_SEQS` inputs ago or more without
    /// restating their cells (`acknowledged`, from the own player's states): the server's word
    /// held on them, if any, to apply.
    pub fn give_up(&mut self, acknowledged: u32) -> Vec<BlockUpdate> {
        let mut out = Vec::new();
        self.pending.retain(|_, edit| {
            if acknowledged < edit.seq.saturating_add(GIVE_UP_SEQS) {
                return true;
            }
            out.extend(edit.held.take());
            false
        });
        out
    }

    /// Whether the server's crack `crack` is to be drawn, `me` the local player and `last_seq`
    /// its last input: not on a cell with an edit pending, nor one of the local player on a
    /// block it hit within `LIVE_CRACK_SEQS` inputs, which the client predicts ahead of it. The
    /// hits older than that are forgotten.
    pub fn takes_crack(&mut self, crack: &BlockCrack, me: Option<PlayerId>, last_seq: u32) -> bool {
        self.hits
            .retain(|_, seq| seq.saturating_add(LIVE_CRACK_SEQS) >= last_seq);
        if self.is_pending(crack.position) {
            return false;
        }
        !(crack.miner.is_some() && crack.miner == me && self.hits.contains_key(&crack.position))
    }

    /// Whether a settled cell asked for the moves of the local player to be replayed since the
    /// last call.
    pub fn take_reconcile(&mut self) -> bool {
        std::mem::take(&mut self.reconcile)
    }

    /// Forgets everything: a new session.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Forgets the edits of the last session.
pub fn forget_block_predictions(mut ledger: ResMut<BlockPredictionLedger>) {
    ledger.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockData, BlockDirection, BlockId};

    const CELL: IVec3 = IVec3::new(3, 4, 5);

    fn dirt() -> BlockData {
        BlockData::new(BlockId::Dirt, BlockDirection::Front)
    }

    fn update(block: Option<BlockData>) -> BlockUpdate {
        BlockUpdate {
            position: CELL,
            block,
            generation: None,
        }
    }

    #[test]
    fn a_stale_update_of_a_predicted_cell_is_held_until_the_server_simulated_the_edit() {
        let blocks = ChunkMap::default();
        let mut ledger = BlockPredictionLedger::default();
        // The client broke the dirt in its input 10; the server still had it at its input 8
        ledger.predict(CELL, 10);
        assert!(ledger
            .arrive(8, vec![update(Some(dirt()))], &blocks, None)
            .is_empty());
        assert!(ledger.is_pending(CELL));
        // The server simulated the break: its word comes with the acknowledgement
        let out = ledger.arrive(10, vec![update(None)], &blocks, None);
        assert_eq!(out, vec![update(Some(dirt())), update(None)]);
        assert!(!ledger.is_pending(CELL));
        // Settled: the next updates of the cell are applied as they come
        assert_eq!(
            ledger.arrive(11, vec![update(Some(dirt()))], &blocks, None),
            vec![update(Some(dirt()))]
        );
    }

    #[test]
    fn a_refused_edit_is_undone_by_the_restatement_of_its_cell() {
        let blocks = ChunkMap::default();
        let mut ledger = BlockPredictionLedger::default();
        // The client placed dirt in its input 20, which the server refused (no target there),
        // and restated the cell, empty, with the acknowledgement
        ledger.predict(CELL, 20);
        assert_eq!(
            ledger.arrive(20, vec![update(None)], &blocks, None),
            vec![update(None)]
        );
        // A batch acknowledging the input without the cell settles it as it is: what was held
        ledger.predict(CELL, 30);
        assert!(ledger
            .arrive(25, vec![update(None)], &blocks, None)
            .is_empty());
        assert_eq!(
            ledger.arrive(31, Vec::new(), &blocks, None),
            vec![update(None)]
        );
    }

    #[test]
    fn an_edit_never_restated_is_given_up_after_two_seconds() {
        let mut ledger = BlockPredictionLedger::default();
        ledger.predict(CELL, 40);
        assert!(ledger.give_up(40 + GIVE_UP_SEQS - 1).is_empty());
        assert!(ledger.is_pending(CELL));
        assert!(ledger.give_up(40 + GIVE_UP_SEQS).is_empty());
        assert!(!ledger.is_pending(CELL));
    }

    #[test]
    fn a_settled_cell_that_changes_by_the_player_asks_for_its_moves_to_be_replayed() {
        let mut blocks = ChunkMap::default();
        blocks.insert_chunk(IVec3::ZERO, shared::world::Chunk::new());
        // A ghost block under the feet, which the server refused
        blocks.set_block(CELL, dirt());
        let feet = bevy::math::bounding::Aabb3d::new(
            CELL.as_vec3() + Vec3::new(0.5, 1.9, 0.5),
            Vec3::new(0.4, 0.9, 0.4),
        );
        let mut ledger = BlockPredictionLedger::default();
        ledger.predict(CELL, 5);
        ledger.arrive(5, vec![update(None)], &blocks, Some(feet));
        assert!(ledger.take_reconcile());
        assert!(!ledger.take_reconcile(), "once");
        // Far from the player, or the same block: nothing to replay
        ledger.predict(CELL, 6);
        ledger.arrive(6, vec![update(Some(dirt()))], &blocks, Some(feet));
        assert!(!ledger.take_reconcile());
    }

    #[test]
    fn the_server_cracks_of_a_block_the_player_still_hits_are_dropped() {
        let mut ledger = BlockPredictionLedger::default();
        let crack = |miner| BlockCrack {
            position: CELL,
            progress: 40,
            miner,
        };
        ledger.hit(CELL, 100);
        // its own, while it hits: older than the client's
        assert!(!ledger.takes_crack(&crack(Some(1)), Some(1), 110));
        // another miner's, always
        assert!(ledger.takes_crack(&crack(Some(2)), Some(1), 110));
        // its own once it stopped hitting: the mending
        assert!(ledger.takes_crack(&crack(Some(1)), Some(1), 100 + LIVE_CRACK_SEQS + 1));
        // none on a cell with an edit pending
        ledger.predict(CELL, 140);
        assert!(!ledger.takes_crack(&crack(Some(2)), Some(1), 140));
    }

    // ---------------------------------------------------------------------------------------
    // A client and its server 50 ms apart each way (100 ms of round trip), both simulating the
    // inputs of the client (`simulate_player_block_interactions`), the server broadcasting at
    // its world ticks
    // ---------------------------------------------------------------------------------------

    use shared::messages::{NetworkAction, PlayerFrameInput};
    use shared::players::blocks::{simulate_player_block_interactions, CallerType};
    use shared::players::Player;
    use std::collections::VecDeque;

    /// The real-time ticks a message takes one way: 50 ms.
    const ONE_WAY: u64 = 3;
    const ME: PlayerId = 1;

    /// What the server sends at a broadcast: the input it acknowledges, its block updates and
    /// its cracks.
    type Broadcast = (u32, Vec<BlockUpdate>, Vec<BlockCrack>);

    struct Lagged {
        client: (Player, ChunkMap),
        server: (Player, ChunkMap),
        ledger: BlockPredictionLedger,
        up: VecDeque<(u64, PlayerFrameInput)>,
        down: VecDeque<(u64, Broadcast)>,
        tick: u64,
        /// The last input the server simulated.
        acked: u32,
        /// The cracks of the server the client was sent behind its own: each a step back
        /// had it drawn it.
        behind: usize,
    }

    impl Lagged {
        fn new(player: Player, client: ChunkMap, server: ChunkMap) -> Self {
            Self {
                client: (player.clone(), client),
                server: (player, server),
                ledger: BlockPredictionLedger::default(),
                up: VecDeque::new(),
                down: VecDeque::new(),
                tick: 0,
                acked: 0,
                behind: 0,
            }
        }

        /// The server sends what changed since its last broadcast.
        fn broadcast(&mut self) {
            let world = &mut self.server.1;
            let updates: Vec<BlockUpdate> = world
                .take_changed_blocks()
                .into_iter()
                .map(|position| BlockUpdate {
                    position,
                    block: world.get_block(position).copied(),
                    generation: None,
                })
                .collect();
            let cracks: Vec<BlockCrack> = world
                .take_changed_cracks()
                .into_iter()
                .filter(|(position, _)| world.get_block(*position).is_some())
                .map(|(position, before)| {
                    let now = world.crack(position);
                    BlockCrack {
                        position,
                        progress: now.map_or(0, |crack| crack.progress),
                        miner: now.or(before).and_then(|crack| crack.miner),
                    }
                })
                .collect();
            if !updates.is_empty() || !cracks.is_empty() {
                let at = self.tick + ONE_WAY;
                self.down.push_back((at, (self.acked, updates, cracks)));
            }
        }

        /// A tick: the client predicts `input` on the cells `watched`, the server simulates
        /// the inputs come and broadcasts at its world ticks, the client reads what came.
        fn step(&mut self, mut input: PlayerFrameInput, watched: &[IVec3]) {
            self.tick += 1;
            let seq = self.tick as u32;
            input.seq = seq;
            input.delta_ms = shared::fixed_step_ms(u64::from(seq));
            let (player, world) = &mut self.client;
            let before: Vec<_> = watched
                .iter()
                .map(|&cell| {
                    (
                        world.get_block(cell).copied(),
                        world.cracks().progress(cell),
                    )
                })
                .collect();
            simulate_player_block_interactions(player, world, &input, CallerType::Client);
            for (&cell, (block, progress)) in watched.iter().zip(before) {
                if world.get_block(cell).copied() != block {
                    self.ledger.predict(cell, seq);
                    input.predicted_block.get_or_insert(cell);
                } else if world.cracks().progress(cell) > progress {
                    self.ledger.hit(cell, seq);
                }
            }
            world.take_changed_blocks();
            world.take_changed_cracks();
            self.up.push_back((self.tick + ONE_WAY, input));

            while self.up.front().is_some_and(|(at, _)| *at <= self.tick) {
                let (_, input) = self.up.pop_front().unwrap();
                let (player, world) = &mut self.server;
                simulate_player_block_interactions(player, world, &input, CallerType::Server);
                self.acked = input.seq;
            }
            if self.tick.is_multiple_of(shared::WORLD_TICK_RATIO) {
                self.broadcast();
            }

            while self.down.front().is_some_and(|(at, _)| *at <= self.tick) {
                let (_, (ack, updates, cracks)) = self.down.pop_front().unwrap();
                let world = &mut self.client.1;
                for update in self.ledger.arrive(ack, updates, world, None) {
                    match update.block {
                        Some(block) => world.set_block(update.position, block),
                        None => {
                            world.remove_block(update.position);
                        }
                    }
                }
                for crack in cracks {
                    if crack.progress < world.cracks().progress(crack.position) {
                        self.behind += 1;
                    }
                    if self.ledger.takes_crack(&crack, Some(ME), seq) {
                        world.set_crack(crack.position, crack.progress, crack.miner);
                    }
                }
            }
        }
    }

    /// The cell mined, before the player's eyes.
    const MINED: IVec3 = IVec3::new(0, 0, -3);

    #[test]
    fn a_block_mined_at_100_ms_never_steps_back_nor_comes_back() {
        let eyes = Vec3::splat(0.5);
        let camera = Transform::from_translation(eyes);
        let player = Player::new(ME, "miner".into(), eyes, camera);
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        world.fill_box(MINED, MINED, BlockId::Stone);
        world.take_changed_blocks();
        let mut link = Lagged::new(player, world.clone(), world);
        let click = PlayerFrameInput {
            inputs: [NetworkAction::LeftClick].into(),
            camera,
            ..Default::default()
        };

        // Mined until the client breaks it
        let mut progress = 0;
        while link.client.1.get_block(MINED).is_some() {
            assert!(link.tick < 600, "never broken");
            link.step(click.clone(), &[MINED]);
            let now = link.client.1.cracks().progress(MINED);
            if link.client.1.get_block(MINED).is_some() {
                assert!(
                    now >= progress,
                    "a step back at tick {}: {progress} to {now}",
                    link.tick
                );
                progress = now;
            }
        }
        assert!(
            link.behind > 0,
            "the server's cracks came behind the client's"
        );
        assert!(link.ledger.is_pending(MINED));
        // The server restates the block before it simulated the break (a mod, a neighbour):
        // stale, held
        link.server.1.touch_block(MINED);
        link.broadcast();

        // Released: the block never comes back, its edit settled
        for _ in 0..30 {
            link.step(
                PlayerFrameInput {
                    camera,
                    ..Default::default()
                },
                &[MINED],
            );
            assert!(
                link.client.1.get_block(MINED).is_none(),
                "came back at {}",
                link.tick
            );
            assert_eq!(link.client.1.cracks().progress(MINED), 0);
        }
        assert!(!link.ledger.is_pending(MINED), "settled");
        assert!(link.server.1.get_block(MINED).is_none());
    }

    #[test]
    fn a_block_placed_against_one_the_server_no_longer_has_is_taken_back_within_a_round_trip() {
        let against = IVec3::new(0, 0, -1);
        let placed = IVec3::ZERO;
        let eyes = Vec3::new(0.5, 0.5, 2.5);
        let camera = Transform::from_translation(eyes);
        let mut player = Player::new(ME, "builder".into(), eyes, camera);
        player.inventory.inner.insert(
            0,
            shared::world::ItemStack {
                item_id: shared::world::ItemId::Dirt,
                item_type: shared::world::ItemId::Dirt.get_default_type(),
                nb: 2,
            },
        );
        let server = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::ZERO);
        let mut client = server.clone();
        // another player broke the block the client still draws
        client.fill_box(against, against, BlockId::Stone);
        client.take_changed_blocks();
        let mut link = Lagged::new(player, client, server);
        let click = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };
        link.step(click, &[against, placed]);
        assert!(link.client.1.get_block(placed).is_some(), "predicted");
        assert!(link.ledger.is_pending(placed));
        let release = PlayerFrameInput {
            camera,
            ..Default::default()
        };
        let mut ghost_ticks = 1;
        while link.client.1.get_block(placed).is_some() {
            assert!(ghost_ticks < 12, "the ghost outlived its round trip");
            link.step(release.clone(), &[against, placed]);
            ghost_ticks += 1;
        }
        // refused for want of a target, its cell restated empty with the acknowledgement
        assert!(link.server.1.get_block(placed).is_none());
        assert!(!link.ledger.is_pending(placed));
        for _ in 0..10 {
            link.step(release.clone(), &[against, placed]);
            assert!(link.client.1.get_block(placed).is_none());
        }
    }
}
