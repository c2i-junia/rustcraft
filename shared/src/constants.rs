use bevy::prelude::*;

pub use rustcraft_protocol::{DEFAULT_PORT, PROTOCOL_ID};
pub const TICKS_PER_SECOND: u64 = 20;
/// Length of a day and night cycle: twenty minutes, as in Minecraft. A cycle starts at sunset,
/// so its first half is the night (`client/src/world/celestial.rs`). Bump `PROTOCOL_ID` with
/// it: a client and a server must see the sun at the same place.
pub const DAY_DURATION_IN_TICKS: u64 = TICKS_PER_SECOND * 60 * 20;
/// When the sun is at its highest, counted from the start of a cycle.
pub const NOON_IN_DAY: u64 = DAY_DURATION_IN_TICKS * 3 / 4;
/// When the moon is at its highest, counted from the start of a cycle.
pub const MIDNIGHT_IN_DAY: u64 = DAY_DURATION_IN_TICKS / 4;
/// The clock of a new world: 75 seconds after sunrise, the sun already high enough (22°) for full
/// daylight. Worlds already saved keep theirs.
pub const NEW_WORLD_TIME: u64 = DAY_DURATION_IN_TICKS * 9 / 16;
pub const CHUNK_SIZE: i32 = 16;
/// The chunks within a player's render distance (`chunk_distance`) are generated and sent to
/// its client. Each player asks for its own, which the server keeps between
/// `MIN_RENDER_DISTANCE` and its maximum.
pub const MIN_RENDER_DISTANCE: u32 = 1;
/// The largest render distance a server grants when it is not told otherwise: all a client may
/// ask for. The chunks within 64 are 129² columns of 17 chunks
/// (`world::MAX_VERTICAL_RENDER_DISTANCE`), 282897 per player.
pub const DEFAULT_MAX_RENDER_DISTANCE: u32 = 64;

/// The most players a server holds at once, and what it holds when it is not told otherwise.
pub const MAX_PLAYERS: usize = 64;
/// The client waits for the chunks within this many chunks of its spawn before entering the
/// game. Every render distance reaches it, and the nearest chunks come first: bump
/// `PROTOCOL_ID` with it.
pub const SPAWN_CHUNK_RADIUS: i32 = MIN_RENDER_DISTANCE as i32;
/// A chunk a client has is unloaded once it is more than its render distance plus
/// `UNLOAD_MARGIN` chunks from its player, so that walking to and fro across a chunk border
/// neither unloads nor sends anything.
pub const UNLOAD_MARGIN: i32 = 1;
/// How far from its player, in chunks along x and z, a client is told of the mobs: the smaller
/// of this and its render distance, whatever the render distance, so that a large one costs
/// chunks but not thousands of animals. Above and below, as far as its chunks reach
/// (`world::vertical_render_distance`). A fixed distance for now, which a setting may choose
/// later.
pub const MOB_VIEW_DISTANCE: i32 = 12;
/// A mob a client was told of is forgotten only once it is this many chunks beyond the mob view
/// distance, so that one on the border is not sent and taken back over and over.
pub const MOB_VIEW_MARGIN: i32 = 1;
/// How far from a player, in chunks along x and z and at any height, the mobs live: one
/// farther from every player sleeps (it neither moves nor thinks, `mob::sleep` on the server),
/// and stands still in the view of a client between this and `MOB_VIEW_DISTANCE`. Around the
/// twins of the portals a player sees too, as far, or their own radius when smaller.
pub const MOB_SIMULATION_DISTANCE: i32 = 8;
pub const MAX_INVENTORY_SLOTS: u32 = 4 * 9;
/// The first slots of the inventory, the ones the hotbar shows.
pub const HOTBAR_SLOTS: u32 = 9;
pub const HALF_BLOCK: Vec3 = Vec3 {
    x: 0.5,
    y: 0.5,
    z: 0.5,
};

/// Most inputs the server accepts from one client in one tick; the excess is dropped.
///
/// A client records one input per rendered frame and uploads them at the tick rate (20 Hz), so
/// a message holds the frames of 50 ms: 3 at 60 fps, 12 at 240 fps, 50 at 1000 fps. The
/// messages a stalled server received meanwhile are read together in its next tick: 512 covers
/// a two second stall of a 240 fps client, and bounds the work one client can ask per tick to
/// what a 10000 fps client would.
pub const MAX_INPUTS_PER_TICK: usize = 512;

/// Most inventory actions one input may carry; the excess is ignored. A person clicks a few
/// times per frame at most, and an action costs a few slot lookups: this bounds what a client
/// can ask per input, like `MAX_INPUTS_PER_TICK` bounds the inputs.
pub const MAX_INVENTORY_ACTIONS_PER_INPUT: usize = 32;
