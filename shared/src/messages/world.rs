use std::collections::HashMap;

use crate::messages::PlayerId;
use crate::world::{BlockData, Chunk, DroppedItemId, ItemStack, MobId, ServerMob};
use bevy::math::{IVec3, Vec3};
use bevy::prelude::Message;
use serde::{Deserialize, Serialize};

/// WorldUpdate is a message sent from the server to the client to update the client's world state.
/// Only chunks which have been updated since the last message are sent.
#[derive(Default, Serialize, Deserialize, Debug, Clone)]
pub struct WorldUpdate {
    pub tick: u64,
    pub time: u64,
    /// Written as each chunk holds its cells (`codec::wire_chunks`).
    #[serde(with = "crate::codec::wire_chunks")]
    pub new_map: HashMap<IVec3, Chunk>,
    pub mobs: HashMap<MobId, ServerMob>,
    /// The generation of these copies of their chunks (`BlockUpdate::generation`): the
    /// broadcast of the server that sent them, which only grows. 0 is that of the chunks a
    /// client keeps and is told unchanged (`ChunksUnchanged`), always the first copy it has.
    pub generation: u64,
}

/// The current state of one block, sent by the server after the block changed.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct BlockUpdate {
    /// Global block position.
    pub position: IVec3,
    /// The block now at `position`, `None` for air.
    pub block: Option<BlockData>,
    /// The copy of its chunk the update is made on (`WorldUpdate::generation`). The update
    /// travels on the gameplay channel and the chunk on its own, so either may come first: the
    /// client holds an update back until it has that copy, and drops it once it has a later
    /// one, which holds it (`world::block_order`). None for an update tied to no copy (a scene
    /// of a ghost), applied to the chunk the client has, if it has it.
    pub generation: Option<u64>,
}

/// The updates of the blocks a broadcast tells a client, on the gameplay channel.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct BlockUpdates {
    /// The last input of the client's player the server had simulated when it sent them
    /// (`PlayerFrameInput::seq`, 0 for none): the edits of that input and of every one before
    /// it are in these updates or in earlier ones, so that the client settles the edits it
    /// predicted up to it (`BlockPredictionLedger`), and holds back an update of a cell where
    /// it predicted a later one.
    pub ack_input_seq: u32,
    pub updates: Vec<BlockUpdate>,
}

/// The crack of a block being mined (`world::mining`), as the server has it now: sent to the
/// clients that have its chunk when it changed, on the gameplay channel.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct BlockCrack {
    pub position: IVec3,
    /// 0 once it is mended, or its block gone.
    pub progress: u8,
    /// The player whose hit cracked it last: a client predicts the cracks of its own player,
    /// and never takes the server's late word on one it is mining.
    pub miner: Option<PlayerId>,
}

/// What a client is told of a dropped item: enough to draw it and to move it until the next
/// update.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DroppedItemState {
    pub stack: ItemStack,
    pub position: Vec3,
    pub velocity: Vec3,
    /// How many portals the item went through (`DroppedItem::passes`): when it changes, the
    /// client puts the item where it is told at once.
    pub passes: u32,
    /// What an orb is worth (`DroppedItem::experience`); 0 for an item.
    pub experience: u32,
}

/// Why a client no longer has a dropped item. Append only, like the other enums of the wire.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum ItemRemoval {
    /// It vanished, fell out of the world, or left the chunks the client has.
    Gone,
    PickedUp(PlayerId),
    /// It was added to the stack of the other item.
    Merged(DroppedItemId),
}

/// The dropped items that appeared or changed near a player, and the ones it no longer has, on
/// the reliable gameplay channel, as of the server's real-time tick `tick` (`RealtimeTick`): an
/// item that only moves goes in the `ItemMotions` of the snapshot channel, and once more here
/// when it comes to rest. A client applies the upserts before the removals: an item may merge
/// into one it just learnt of.
#[derive(Message, Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct DroppedItemsUpdate {
    pub tick: u64,
    pub upserts: Vec<(DroppedItemId, DroppedItemState)>,
    pub removals: Vec<(DroppedItemId, ItemRemoval)>,
}

/// Where some dropped items a client has are, as of the server's real-time tick `tick`
/// (`RealtimeTick`), on the unreliable snapshot channel: the items move at the world rate, and
/// the client draws them on the timeline of the others (`RemoteClock::render_tick`), between the
/// motions around it. A lost one is followed by the next; the last one of an item that comes to
/// rest is followed by its state, reliably (`DroppedItemsUpdate`).
#[derive(Message, Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct ItemMotions {
    pub tick: u64,
    pub items: Vec<ItemMotion>,
}

/// Where a dropped item is (the centre of its box), and how many portals it went through
/// (`DroppedItemState::passes`): a change is drawn at once, not eased across.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct ItemMotion {
    pub id: DroppedItemId,
    pub position: Vec3,
    pub passes: u32,
}

impl DroppedItemsUpdate {
    pub fn is_empty(&self) -> bool {
        self.upserts.is_empty() && self.removals.is_empty()
    }
}
