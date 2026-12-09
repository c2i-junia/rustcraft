use bevy::prelude::*;

pub use rustcraft_protocol::{DEFAULT_PORT, PROTOCOL_HASH, PROTOCOL_ID, PROTOCOL_VERSION};

/// The real-time rate of a server (`docs/design/netcode-v2.md`, §1): its fixed step runs this
/// many times a second, and each of them takes one input of each client, moves the players,
/// lands their blows, flies the projectiles and sends the snapshot. The clients predict their
/// player at the same rate.
pub const REALTIME_TICKS_PER_SECOND: u64 = 60;
/// The seconds of a real-time tick.
pub const REALTIME_TICK_SECS: f64 = 1.0 / REALTIME_TICKS_PER_SECOND as f64;
/// The least and the most a client draws the others behind the server, in seconds
/// (`RemoteClock::interpolation_delay_secs`): two real-time ticks on a clean link, up to 120 ms
/// as the jitter of its snapshots grows. The cap of the rewind of its blows counts the delay it
/// tells within them (`PlayerFrameInput::interpolation_ms`).
pub const MIN_INTERPOLATION_DELAY_SECS: f64 = 2.0 * REALTIME_TICK_SECS;
pub const MAX_INTERPOLATION_DELAY_SECS: f64 = 0.120;
/// The duration of a real-time tick, rounded up to the nanosecond: `WORLD_TICK_RATIO` of them
/// make a world tick, never less, so that a clock stepped by world ticks runs every real-time
/// tick of them.
pub const REALTIME_TICK: std::time::Duration = std::time::Duration::from_nanos(16_666_667);
/// The most inputs in a row a server makes up for a client whose input is missing at its tick
/// (`server::network::input_queue`), from the keys of its last one: 3 ticks, 50 ms. A client
/// that sent nothing for longer stopped (it is dead, its terrain is missing, its frames stall):
/// its player is left still. A client whose frame stalls past the steps a frame runs plays that
/// much of the time it overran by the same way first (`SimClock::coasted`).
pub const MAX_COAST_TICKS: u32 = 3;
/// The world rate: one real-time tick in `WORLD_TICK_RATIO` is also a world tick, which runs
/// the rest of the world (liquids, growth, fire, mobs, survival, weather, mods, saves) and
/// counts `ServerTime`, the clock of the day.
pub const WORLD_TICKS_PER_SECOND: u64 = 20;
/// How many real-time ticks make a world tick.
pub const WORLD_TICK_RATIO: u64 = REALTIME_TICKS_PER_SECOND / WORLD_TICKS_PER_SECOND;
/// The seconds of a world tick, which the systems of the world rate step by.
pub const WORLD_TICK_SECS: f32 = 1.0 / WORLD_TICKS_PER_SECOND as f32;
/// The world rate under its old name: every `*_TICKS` constant of the game, of its content and
/// of the mods counts world ticks.
pub const TICKS_PER_SECOND: u64 = WORLD_TICKS_PER_SECOND;

/// The milliseconds the fixed step numbered `step` integrates (`PlayerFrameInput::delta_ms` of
/// the input numbered so): 16, 17, 17, 16, 17, 17... so that any 3 steps in a row make 50 ms and
/// 60 make a second, as the real-time ticks do. A client and the server derive it from the
/// number alone, so they always integrate the same time, and the server never takes a client's
/// word for it.
pub const fn fixed_step_ms(step: u64) -> u64 {
    let ms_per_three = 3000 / REALTIME_TICKS_PER_SECOND;
    let step = step % 3;
    (step + 1) * ms_per_three / 3 - step * ms_per_three / 3
}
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

/// Most inventory actions one input may carry; the excess is ignored. A person clicks a few
/// times per frame at most, and an action costs a few slot lookups: this bounds what a client
/// can ask per input, as its input queue on the server bounds the inputs (one per real-time
/// tick).
pub const MAX_INVENTORY_ACTIONS_PER_INPUT: usize = 32;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_fixed_steps_make_a_world_tick_and_sixty_a_second() {
        assert_eq!(WORLD_TICK_RATIO, 3);
        for first in 0..100 {
            let three: u64 = (first..first + 3).map(fixed_step_ms).sum();
            assert_eq!(three, 1000 / WORLD_TICKS_PER_SECOND, "from step {first}");
            let second: u64 = (first..first + REALTIME_TICKS_PER_SECOND)
                .map(fixed_step_ms)
                .sum();
            assert_eq!(second, 1000);
        }
        assert!((16..=17).all(|ms| (0..9).map(fixed_step_ms).any(|step| step == ms)));
    }

    #[test]
    fn world_ticks_of_real_time_ticks_are_never_short_of_a_world_tick() {
        let world = REALTIME_TICK * WORLD_TICK_RATIO as u32;
        assert!(world >= std::time::Duration::from_millis(50));
        assert!(world - std::time::Duration::from_millis(50) < std::time::Duration::from_micros(1));
    }
}
