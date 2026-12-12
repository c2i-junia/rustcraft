//! The tape of the replays: what this client received of the world, frame by frame, as it
//! applied it, and the blocks its map changed in each frame, kept for `KEEP_SECONDS`.
//!
//! A replay is faithful by construction rather than by a list of what to sample: it applies the
//! messages the client applied in the game again, through the same code
//! (`network::world::update_world_from_network`), so that whatever the game draws of them is drawn
//! again, a projectile, a roll, the item in a hand, a blow or a death alike. Only the messages of
//! the world as every player sees it are kept (`replayable`), not those of the screens of this
//! player (its inventory, its chat, the bars of a round). The blocks are kept as the map changed
//! them (`ChunkMap::keep_journal`), each with the block before and after it, whoever changed them:
//! the server, or this client's prediction.
//!
//! The player of this client is drawn by its own prediction, not by what the server sends of it:
//! the tape keeps it as the others see it (`PlayerMotion::of` its predicted state), once a tick
//! of the server, as a snapshot of the others would bring it. A replay draws it as another player
//! (`DOUBLE`), whose camera may follow it.
//!
//! What the frames dropped from the tape did is kept in a state of the world as the messages tell
//! it (`Replica`): the players, the mobs, the dropped items, the primed TNT and the open chests,
//! which a replay starts from (`Replica::opening`), as a client that joined then would.

use std::collections::{BTreeMap, HashMap, VecDeque};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use shared::messages::mob::{MobStates, MobUpdateEvent};
use shared::messages::{
    DroppedItemState, DroppedItemsUpdate, PlayerId, PlayerMotion, PlayerSnapshot, PlayerSpawnEvent,
    PlayerStateView, PrimedTntView, ServerToClientMessage, WorldUpdate,
};
use shared::world::{BlockData, DroppedItemId, MobId};

/// How long the tape keeps what the client received, in seconds: a replay of a round reaches a
/// minute back at most (`server::mods`, `REPLAY_REACH`).
pub const KEEP_SECONDS: u64 = 75;

/// The most frames the tape keeps, whatever their ticks: a server that sends no snapshot (a
/// world loading) moves no tick on.
pub const MOST_FRAMES: usize = 20_000;

/// The id the player of this client is drawn with in a replay, as another player: its own id is
/// the one of the player it plays.
pub const DOUBLE: PlayerId = PlayerId::MAX - 7;

/// A block the map of the client changed, with the block there before and after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockChange {
    pub at: IVec3,
    pub before: Option<BlockData>,
    pub after: Option<BlockData>,
}

/// What the client applied in one of its frames: the server's tick it was at (the last
/// `PlayerSnapshot`, `MobMotions` or `ItemMotions`), the messages of the world in the order it
/// applied them, and the blocks its map changed.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Frame {
    pub tick: u64,
    pub messages: Vec<ServerToClientMessage>,
    pub blocks: Vec<BlockChange>,
}

impl Frame {
    fn is_empty(&self) -> bool {
        self.messages.is_empty() && self.blocks.is_empty()
    }
}

/// Whether a replay plays `message` again: what it tells of the world as every player sees it.
/// The blocks are not among them: the tape keeps them as the map changed them (`Frame::blocks`).
pub fn replayable(message: &ServerToClientMessage) -> bool {
    use ServerToClientMessage as M;
    matches!(
        message,
        M::PlayerSpawn(_)
            | M::PlayerState(_)
            | M::PlayerSnapshot(_)
            | M::PlayerLeft(_)
            | M::PlayerStruck(_)
            | M::MobUpdate(_)
            | M::MobStates(_)
            | M::MobMotions(_)
            | M::MobRemoved(..)
            | M::MobSlain(_)
            | M::MobOutOfView(_)
            | M::DroppedItems(_)
            | M::ItemMotions(_)
            | M::PrimedTnts(_)
            | M::ChestLids(_)
            | M::Blast { .. }
            | M::LightningStrike { .. }
            | M::PortalShot { .. }
            | M::SpellCast(_)
            | M::SpellImpact(_)
            | M::ModSound { .. }
            | M::BlockCracks(_)
            | M::PlayerSlain(_)
    )
}

/// Whether a message that comes while a replay plays waits for its end: what it would change of
/// the world the replay draws (the blocks and the chunks too).
pub fn held_in_a_replay(message: &ServerToClientMessage) -> bool {
    use ServerToClientMessage as M;
    replayable(message)
        || matches!(
            message,
            M::BlockUpdates(_) | M::WorldUpdate(_) | M::ChunkUnloads(_) | M::ChunksUnchanged(_)
        )
}

/// The server's tick a message is of, when it tells one.
fn tick_of(message: &ServerToClientMessage) -> Option<u64> {
    use ServerToClientMessage as M;
    match message {
        M::PlayerSnapshot(snapshot) => Some(snapshot.tick),
        M::MobStates(states) => Some(states.tick),
        M::MobMotions(motions) => Some(motions.tick),
        M::ItemMotions(motions) => Some(motions.tick),
        M::DroppedItems(update) => Some(update.tick).filter(|&tick| tick > 0),
        _ => None,
    }
}

/// What a player is, as the messages told it: how it was announced, its view and where it was
/// last, at which tick.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SeenPlayer {
    pub spawn: Option<PlayerSpawnEvent>,
    pub view: Option<PlayerStateView>,
    pub motion: Option<(u64, PlayerMotion)>,
}

/// The world as the messages of the tape tell it at a moment: what a replay starts from, as a
/// client that joined then would be told it (`opening`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Replica {
    pub players: BTreeMap<PlayerId, SeenPlayer>,
    pub mobs: BTreeMap<MobId, (u64, shared::world::ServerMob)>,
    pub items: BTreeMap<DroppedItemId, (u64, DroppedItemState)>,
    pub tnts: Vec<PrimedTntView>,
    pub lids: Vec<IVec3>,
    pub tick: u64,
}

impl Replica {
    /// Takes `message` in, as the client applies it.
    pub fn apply(&mut self, message: &ServerToClientMessage) {
        use ServerToClientMessage as M;
        if let Some(tick) = tick_of(message) {
            self.tick = self.tick.max(tick);
        }
        match message {
            M::PlayerSpawn(spawn) => {
                let seen = self.players.entry(spawn.id).or_default();
                // a player announced twice keeps its first announcement, as the client does
                if seen.spawn.is_none() {
                    seen.spawn = Some(spawn.clone());
                }
            }
            M::PlayerState(view) => {
                self.players.entry(view.id).or_default().view = Some(view.clone());
            }
            M::PlayerSnapshot(snapshot) => {
                for motion in &snapshot.others {
                    let Some(seen) = self.players.get_mut(&motion.id) else {
                        continue;
                    };
                    if seen.spawn.is_none() {
                        continue;
                    }
                    if seen.motion.is_none_or(|(tick, _)| snapshot.tick > tick) {
                        seen.motion = Some((snapshot.tick, *motion));
                    }
                }
            }
            M::PlayerLeft(id) => {
                self.players.remove(id);
            }
            M::MobUpdate(MobUpdateEvent { id, mob }) => {
                self.mobs.insert(*id, (0, mob.clone()));
            }
            M::MobStates(states) => {
                for MobUpdateEvent { id, mob } in &states.mobs {
                    self.mobs.insert(*id, (states.tick, mob.clone()));
                }
            }
            M::MobMotions(motions) => {
                for (id, position, rotation) in motions.iter() {
                    if let Some((told, mob)) = self.mobs.get_mut(&id) {
                        if motions.tick > *told {
                            *told = motions.tick;
                            mob.position = position;
                            mob.rotation = rotation;
                        }
                    }
                }
            }
            M::MobRemoved(id, _) | M::MobSlain(id) | M::MobOutOfView(id) => {
                self.mobs.remove(id);
            }
            M::DroppedItems(update) => {
                for (id, state) in &update.upserts {
                    self.items.insert(*id, (update.tick, state.clone()));
                }
                for (id, _) in &update.removals {
                    self.items.remove(id);
                }
            }
            M::ItemMotions(motions) => {
                for motion in &motions.items {
                    if let Some((told, item)) = self.items.get_mut(&motion.id) {
                        if motions.tick >= *told {
                            *told = motions.tick;
                            item.position = motion.position;
                            item.passes = motion.passes;
                        }
                    }
                }
            }
            M::PrimedTnts(tnts) => self.tnts.clone_from(tnts),
            M::ChestLids(lids) => self.lids.clone_from(lids),
            _ => {}
        }
    }

    /// The messages that tell a client with nothing of the world what this replica holds: its
    /// players announced where they last were, with their views and their motions, its mobs,
    /// its dropped items, its primed TNT and its open chests.
    pub fn opening(&self) -> Vec<ServerToClientMessage> {
        use ServerToClientMessage as M;
        let mut messages = Vec::new();
        let mut motions = Vec::new();
        for seen in self.players.values() {
            let Some(spawn) = &seen.spawn else {
                continue;
            };
            let mut spawn = spawn.clone();
            if let Some((_, motion)) = seen.motion {
                spawn.data.position = motion.position;
                spawn.data.camera_transform.rotation = motion.orientation.rotation();
                motions.push(motion);
            }
            messages.push(M::PlayerSpawn(spawn));
            if let Some(view) = &seen.view {
                messages.push(M::PlayerState(view.clone()));
            }
        }
        if !motions.is_empty() {
            messages.push(M::PlayerSnapshot(PlayerSnapshot {
                tick: self.tick,
                own: None,
                others: motions,
            }));
        }
        if !self.mobs.is_empty() {
            messages.push(M::MobStates(MobStates {
                tick: self.tick,
                mobs: (self.mobs.iter())
                    .map(|(&id, (_, mob))| MobUpdateEvent {
                        id,
                        mob: mob.clone(),
                    })
                    .collect(),
            }));
        }
        if !self.items.is_empty() {
            messages.push(M::DroppedItems(DroppedItemsUpdate {
                tick: self.tick,
                upserts: (self.items.iter())
                    .map(|(&id, (_, item))| (id, item.clone()))
                    .collect(),
                removals: Vec::new(),
            }));
        }
        messages.push(M::PrimedTnts(self.tnts.clone()));
        messages.push(M::ChestLids(self.lids.clone()));
        messages
    }
}

/// The tape: the frames of the last `KEEP_SECONDS`, the state of the world before the first of
/// them (`base`), and the frame being recorded.
#[derive(Resource, Debug, Default)]
pub struct Tape {
    /// The player of this client, once the server named it.
    pub own: Option<PlayerId>,
    base: Replica,
    frames: VecDeque<Frame>,
    pending: Frame,
    /// The last tick of the server a message told.
    tick: u64,
    /// The tick the player of this client was last kept at.
    own_tick: u64,
}

impl Tape {
    /// The last tick of the server a message told.
    #[cfg(test)]
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// The frames kept.
    #[cfg(test)]
    pub fn frames(&self) -> &VecDeque<Frame> {
        &self.frames
    }

    /// Keeps `message`, which the client applies now, if a replay plays it again.
    pub fn record(&mut self, message: &ServerToClientMessage) {
        if let Some(tick) = tick_of(message) {
            self.tick = self.tick.max(tick);
        }
        match message {
            // the mobs of a chunk that came, without its blocks: the map keeps those
            ServerToClientMessage::WorldUpdate(WorldUpdate { tick, mobs, .. })
                if !mobs.is_empty() =>
            {
                self.pending
                    .messages
                    .push(ServerToClientMessage::MobStates(MobStates {
                        tick: *tick,
                        mobs: (mobs.iter())
                            .map(|(&id, mob)| MobUpdateEvent {
                                id,
                                mob: mob.clone(),
                            })
                            .collect(),
                    }));
            }
            // its own state, which the client predicts, is kept by `record_own`
            ServerToClientMessage::PlayerSnapshot(snapshot) => {
                if !snapshot.others.is_empty() {
                    self.pending
                        .messages
                        .push(ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
                            own: None,
                            ..snapshot.clone()
                        }));
                }
            }
            message if replayable(message) => self.pending.messages.push(message.clone()),
            _ => {}
        }
    }

    /// Keeps the player of this client as the others see it, once a tick of the server.
    pub fn record_own(&mut self, motion: PlayerMotion) {
        if self.tick <= self.own_tick && self.own_tick != 0 {
            return;
        }
        self.own_tick = self.tick;
        self.pending
            .messages
            .push(ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
                tick: self.tick,
                own: None,
                others: vec![motion],
            }));
    }

    /// Ends the frame: the blocks the map changed in it (`ChunkMap::take_journal`, each with the
    /// block before it), whose blocks after are the next change's before, or `now` for the last.
    pub fn end_frame(
        &mut self,
        journal: Vec<(IVec3, Option<BlockData>)>,
        now: impl Fn(IVec3) -> Option<BlockData>,
    ) {
        self.pending.blocks = changes(journal, now);
        let mut frame = std::mem::take(&mut self.pending);
        if frame.is_empty() {
            return;
        }
        frame.tick = self.tick;
        self.frames.push_back(frame);
        let keep = KEEP_SECONDS * shared::REALTIME_TICKS_PER_SECOND;
        while self.frames.len() > MOST_FRAMES
            || self
                .frames
                .front()
                .is_some_and(|first| first.tick + keep < self.tick)
        {
            let Some(old) = self.frames.pop_front() else {
                break;
            };
            for message in &old.messages {
                self.base.apply(message);
            }
        }
    }

    /// The replay of the ticks `from` to `to` of the tape, with what it starts from and what the
    /// world is once the tape is done; none when the tape does not reach back to `from`.
    pub fn reel(&self, from: u64, to: u64) -> Option<Reel> {
        let own = self.own?;
        let first = self.frames.front()?;
        // a second of grace: the first frame kept may be a little after `from`
        if first.tick > from && from + shared::REALTIME_TICKS_PER_SECOND < first.tick {
            return None;
        }
        let mut opening = self.base.clone();
        let mut frames = Vec::new();
        for frame in &self.frames {
            if frame.tick < from {
                for message in &frame.messages {
                    opening.apply(message);
                }
            } else if frame.tick <= to {
                frames.push(frame.clone());
            }
        }
        let after_window: Vec<BlockChange> = self
            .frames
            .iter()
            .filter(|frame| frame.tick > to)
            .flat_map(|frame| frame.blocks.iter().copied())
            .collect();
        let mut closing = opening.clone();
        for frame in self.frames.iter().filter(|frame| frame.tick >= from) {
            for message in &frame.messages {
                closing.apply(message);
            }
        }
        Some(Reel {
            own,
            from,
            to,
            opening,
            frames,
            after: after_window,
            closing,
        })
    }
}

/// The changes of `journal`, each with the block after it: the before of the next change of
/// its block, or the block there `now` for the last.
pub fn changes(
    journal: Vec<(IVec3, Option<BlockData>)>,
    now: impl Fn(IVec3) -> Option<BlockData>,
) -> Vec<BlockChange> {
    let mut next: HashMap<IVec3, Option<BlockData>> = HashMap::new();
    let mut changes: Vec<BlockChange> = journal
        .into_iter()
        .rev()
        .map(|(at, before)| {
            let after = next.get(&at).copied().unwrap_or_else(|| now(at));
            next.insert(at, before);
            BlockChange { at, before, after }
        })
        .collect();
    changes.reverse();
    changes
}

/// A replay ready to play: the player of this client, the window of ticks, the state it opens
/// on, its frames, the blocks changed after it (which the world of the game holds), and the
/// state of the world at the end of the tape, which the game goes back to.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reel {
    pub own: PlayerId,
    pub from: u64,
    pub to: u64,
    pub opening: Replica,
    pub frames: Vec<Frame>,
    pub after: Vec<BlockChange>,
    pub closing: Replica,
}

/// `message` as a replay applies it: the player of this client as its double, its own state
/// left out (the local player keeps its own), each tick of the server `tick` maps it to.
pub fn retarget(
    message: &ServerToClientMessage,
    own: PlayerId,
    tick: impl Fn(u64) -> u64,
) -> Option<ServerToClientMessage> {
    use ServerToClientMessage as M;
    let id = |player: PlayerId| if player == own { DOUBLE } else { player };
    let mut message = message.clone();
    match &mut message {
        M::PlayerSnapshot(snapshot) => {
            snapshot.own = None;
            snapshot.tick = tick(snapshot.tick);
            for motion in &mut snapshot.others {
                motion.id = id(motion.id);
            }
            if snapshot.others.is_empty() {
                return None;
            }
        }
        M::PlayerSpawn(spawn) => spawn.id = id(spawn.id),
        M::PlayerState(view) => view.id = id(view.id),
        M::PlayerLeft(player) => *player = id(*player),
        M::PlayerStruck(struck) => {
            struck.striker = id(struck.striker);
            struck.target = id(struck.target);
        }
        M::MobStates(states) => states.tick = tick(states.tick),
        M::MobMotions(motions) => motions.tick = tick(motions.tick),
        M::ItemMotions(motions) => motions.tick = tick(motions.tick),
        M::DroppedItems(update) => update.tick = tick(update.tick),
        M::MobRemoved(_, Some(end)) => end.tick = tick(end.tick),
        _ => {}
    }
    Some(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::messages::mob::MobMotions;
    use shared::messages::mob::PackedRotation;
    use shared::world::BlockId;

    fn motion(id: PlayerId, x: f32) -> PlayerMotion {
        PlayerMotion {
            id,
            position: Vec3::new(x, 0.0, 0.0),
            orientation: PackedRotation::of(Quat::IDENTITY),
            teleport_epoch: 0,
            pose: Default::default(),
        }
    }

    fn snapshot(tick: u64, others: Vec<PlayerMotion>) -> ServerToClientMessage {
        ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
            tick,
            own: None,
            others,
        })
    }

    fn spawn(id: PlayerId) -> ServerToClientMessage {
        ServerToClientMessage::PlayerSpawn(PlayerSpawnEvent {
            id,
            name: format!("p{id}"),
            data: Default::default(),
            skin: Default::default(),
        })
    }

    fn block(id: BlockId) -> Option<BlockData> {
        Some(BlockData::new(id, shared::world::BlockDirection::Front))
    }

    #[test]
    fn each_change_of_a_frame_knows_the_block_it_left_even_changed_twice() {
        let at = IVec3::new(1, 2, 3);
        let stone = BlockId::default();
        let changes = changes(vec![(at, None), (at, block(stone))], |_| None);
        assert_eq!(changes[0].before, None);
        assert_eq!(changes[0].after, changes[1].before);
        assert_eq!(changes[1].after, None, "the block there now");
    }

    #[test]
    fn a_reel_opens_on_what_the_frames_before_it_and_the_frames_dropped_told() {
        let mut tape = Tape {
            own: Some(1),
            ..Default::default()
        };
        // a player announced long before, moved since; a mob that came and went
        tape.record(&spawn(2));
        tape.record(&snapshot(60, vec![motion(2, 1.0)]));
        tape.end_frame(Vec::new(), |_| None);
        let late = 60 + (KEEP_SECONDS + 5) * shared::REALTIME_TICKS_PER_SECOND;
        tape.record(&snapshot(late, vec![motion(2, 5.0)]));
        tape.end_frame(Vec::new(), |_| None);
        tape.record(&snapshot(late + 3, vec![motion(2, 6.0)]));
        tape.end_frame(Vec::new(), |_| None);
        assert_eq!(tape.frames().len(), 2, "the oldest frame left the tape");
        let reel = tape.reel(late + 3, late + 3).unwrap();
        let seen = &reel.opening.players[&2];
        assert!(seen.spawn.is_some(), "the announcement of a dropped frame");
        assert_eq!(seen.motion.unwrap().1.position.x, 5.0);
        assert_eq!(reel.closing.players[&2].motion.unwrap().1.position.x, 6.0);
        // the opening announces it where it was
        let opening = reel.opening.opening();
        let announced = opening.iter().find_map(|message| match message {
            ServerToClientMessage::PlayerSpawn(spawn) => Some(spawn.data.position.x),
            _ => None,
        });
        assert_eq!(announced, Some(5.0));
    }

    #[test]
    fn a_mob_moves_in_the_replica_only_by_a_newer_motion() {
        let mut replica = Replica::default();
        let mob = shared::world::ServerMob::new(shared::world::MobKind::Cow, Vec3::ZERO);
        replica.apply(&ServerToClientMessage::MobStates(MobStates {
            tick: 10,
            mobs: vec![MobUpdateEvent { id: 4, mob }],
        }));
        let at = |x: f32| Vec3::new(x, 0.0, 0.0);
        replica.apply(&ServerToClientMessage::MobMotions(MobMotions::new(
            12,
            &[(4, at(2.0), Quat::IDENTITY)],
        )));
        replica.apply(&ServerToClientMessage::MobMotions(MobMotions::new(
            11,
            &[(4, at(1.0), Quat::IDENTITY)],
        )));
        assert_eq!(replica.mobs[&4].1.position, at(2.0));
        replica.apply(&ServerToClientMessage::MobSlain(4));
        assert!(replica.mobs.is_empty());
    }

    #[test]
    fn the_player_of_this_client_plays_as_its_double_and_keeps_its_own_state() {
        let own = 1;
        let message = ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
            tick: 30,
            own: None,
            others: vec![motion(own, 0.0), motion(2, 0.0)],
        });
        let Some(ServerToClientMessage::PlayerSnapshot(snapshot)) =
            retarget(&message, own, |tick| tick * 2)
        else {
            panic!("a snapshot");
        };
        assert_eq!(snapshot.tick, 60);
        assert_eq!(snapshot.others[0].id, DOUBLE);
        assert_eq!(snapshot.others[1].id, 2);
    }

    #[test]
    fn a_roll_a_guard_and_a_bow_drawn_play_again_as_they_were_received() {
        let mut posed = motion(2, 0.0);
        posed.pose.footwork.roll_ms = 300;
        posed.pose.fencing.guard_ms = 120;
        posed.pose.bow_draw_ms = 400;
        let mut own = motion(1, 0.0);
        own.pose.footwork.roll_ms = 200;
        let mut tape = Tape {
            own: Some(1),
            ..Default::default()
        };
        tape.record(&snapshot(10, vec![posed]));
        tape.end_frame(Vec::new(), |_| None);
        // this client's own roll, as its prediction drew it
        tape.record_own(own);
        tape.end_frame(Vec::new(), |_| None);
        let reel = tape.reel(10, 10).expect("the window is on the tape");
        let poses: Vec<(PlayerId, shared::messages::RemotePose)> = (reel.frames.iter())
            .flat_map(|frame| &frame.messages)
            .filter_map(|message| retarget(message, 1, |tick| tick))
            .filter_map(|message| match message {
                ServerToClientMessage::PlayerSnapshot(snapshot) => Some(snapshot.others),
                _ => None,
            })
            .flatten()
            .map(|motion| (motion.id, motion.pose))
            .collect();
        assert!(poses.contains(&(2, posed.pose)), "{poses:?}");
        assert!(poses.contains(&(DOUBLE, own.pose)), "{poses:?}");
    }

    #[test]
    fn the_state_and_the_blocks_of_this_player_are_not_replayed_as_messages() {
        let mut tape = Tape::default();
        tape.record(&ServerToClientMessage::OwnVitals(Default::default()));
        tape.record(&ServerToClientMessage::BlockUpdates(Default::default()));
        tape.end_frame(Vec::new(), |_| None);
        assert!(tape.frames().is_empty());
    }
}
