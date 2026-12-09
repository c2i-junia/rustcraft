# Netcode v2

The specification of the netcode overhaul, pinned before any of it lands (Phase 0). Phases 1 to
5 implement it in order; each phase's lot names the section it closes and turns the matching
measures of `server/tests/netcode_v2.rs` into strict assertions. A choice made here is not
reopened by a phase: a phase that finds it wrong amends this file first, in its own commit.

Goal: a fast duel that is fair at 150 ms of ping with jitter and loss, a prediction that never
snaps on a flat floor, and block edits that never leave a ghost, without making the voxel world
any more expensive to simulate.

## Where we start (main at `d5005f081`)

| Area | Today | File |
|---|---|---|
| Tick | One rate, 20 Hz (`TICKS_PER_SECOND = 20`), for everything: players, mobs, liquids, growth, chunks. | `shared/src/constants.rs`, `server/src/clock.rs` |
| Client input | One `PlayerFrameInput` per **render frame** (variable `delta_ms`), keyed by `time_ms` (Unix ms), predicted in `Update` (`player/controller.rs`), batched and uploaded at 20 Hz in `FixedUpdate` (`network/inputs.rs`). | `client/src/network/inputs.rs` |
| Input transport | `PlayerInputs(Vec<PlayerFrameInput>)` on `CTS_STANDARD_CHANNEL`, `ReliableOrdered`, resend 300 ms. A lost packet stalls every later input a resend time (head-of-line). | `shared/src/channels.rs` |
| Server intake | Every input that arrived is simulated in the next tick, up to `MAX_INPUTS_PER_TICK = 512`: a client that sends more `delta_ms` than real time moves faster. | `server/src/network/handlers.rs::player_inputs`, `server/src/world/simulation.rs::handle_player_inputs_system` |
| Acknowledgement | `PlayerUpdate { movement, last_ack_time, tick, inventory, … }` on `STC_STANDARD_CHANNEL` (reliable). | `shared/src/messages/player.rs` |
| Reconciliation | Exact `predicted == Some(update.movement)` (`MovementState: PartialEq`), else snap to the server's state and replay. No visual smoothing. | `client/src/player/update.rs::reconcile_prediction` |
| Remote players | `RemoteClock` (min-delay offset, 2 % drag per tick) and `RemoteMotion` (lerp between 20 Hz states, 1 tick of extrapolation), drawn `INTERPOLATION_DELAY = 100 ms` behind. Mobs have their own path (`MobMotions`, unreliable `STC_MOB_MOTION_CHANNEL`). | `client/src/player/interpolation.rs` |
| Lag compensation | `BoxHistory`: player boxes at the end of the last `HISTORY_TICKS = 10` ticks, rewound to `PlayerFrameInput::remote_tick`, capped at `REWIND_CAP_TICKS = 6` (300 ms), plus a present-reach check with `PRESENT_LEEWAY = 1.0` block. Players only, no mobs, no projectiles. | `server/src/mob/rewind.rs`, `server/src/mob/combat.rs::foes` |
| Combat | `combat::interact` may return a rewritten input (`rest`) that the rest of the tick moves with; `fencing::step_player` runs from `combat` on the server and from `simulate_player_movement` on the client (`Player::fencing_stepped` guards the double step). | `server/src/mob/combat.rs`, `shared/src/players/{fencing,movement}.rs` |
| Blocks | `BlockData::breaking_progress: u8` stored in the chunk; block edits travel with chunks (`BlockUpdates` on `STC_CHUNK_DATA_CHANNEL`), behind any chunk the channel is sending. | `shared/src/world/blocks.rs`, `shared/src/channels.rs` |
| Bots | `bot_ai::blunders` rolls afresh every call: a bot re-picks between targets tick to tick (dithering). | `crates/minigame-kit/src/bot_ai.rs` |
| Bed Wars fireball | A block (`blocks.fireball`) handled by the pack's mod, not an entity with a motion. | `data/network/bedwars/mod/gameplay/src/lib.rs` |

The measures of these limits are in `server/tests/netcode_v2.rs` (see "Test harness").

## 1. Dual rate and sub-tick (Phase 2)

Two rates on one clock. The server's `FixedUpdate` runs at the real-time rate; the world rate is
every third real-time tick.

```rust
// shared/src/constants.rs
pub const REALTIME_TPS: u64 = 60;                       // 16.667 ms fixed step
pub const WORLD_TPS: u64 = 20;                          // 1 real-time tick in 3
pub const WORLD_EVERY: u64 = REALTIME_TPS / WORLD_TPS;  // 3
pub const TICKS_PER_SECOND: u64 = WORLD_TPS;            // kept: every *_TICKS constant counts world ticks
```

- **Real-time set (60 Hz)**, `ServerSet::Realtime`: input intake (§3), player movement, fencing,
  combat and hit registration, projectiles (arrows, pearls, thrown daggers, fireballs), hitboxes
  and `WorldHistory` (§4), block edits from inputs (§5) and the snapshot (§2).
- **World set (20 Hz)**, `ServerSet::World`, `run_if(tick % WORLD_EVERY == 0)`: liquids, growth,
  fire, random ticks, chunk generation and loading, passive mob macro AI (wander, breeding,
  villagers, spawning), weather, autosave and the mods' 20 Hz timers (`modapi` keeps its tick
  units). Mob *motion* integration and combat mobs' melee run in the real-time set.
- `ServerTime` counts real-time ticks. `WorldTime` (new) counts world ticks; day/night, growth
  and every `*_TICKS` constant of today stay in world ticks, so nothing in content or mods
  changes meaning.
- The client runs its prediction in `FixedUpdate` at `REALTIME_TPS` (no more per-render-frame
  inputs): one `PlayerFrameInput` per fixed tick, `delta_ms` gone (always the fixed step).
- **Sub-tick:** an instant action (a click, a release, a cast, a dodge press) carries
  `subtick: u8`, the fraction of the tick at which it happened, quantized to 1/256. The server
  uses it to place the action's ray between the previous and current camera, and to place the
  lag-compensation time (§4); movement stays integrated per whole tick.
- **Render interpolation:** the client keeps the previous and current predicted states and
  draws `prev.lerp(curr, alpha)` with `alpha = Time<Fixed>::overstep_fraction()`. The camera
  turns at render rate; only the body's position is interpolated.

### As built (amended with the 60/20 Hz lot)

- Names: `REALTIME_TICKS_PER_SECOND = 60`, `WORLD_TICKS_PER_SECOND = 20`, `WORLD_TICK_RATIO = 3`,
  `REALTIME_TICK` (16 666 667 ns), `REALTIME_TICK_SECS`; `TICKS_PER_SECOND` stays the world rate.
- No `ServerSet::Realtime`/`World` split and no `WorldTime`: the server's `FixedUpdate` runs at
  60 Hz, `RealtimeTick` counts its ticks, and the world systems take `run_if(on_world_tick)`
  (one tick in 3, the first). `ServerTime` keeps counting world ticks, so every `*_TICKS`
  constant, the day and the mods keep their meaning. At 60 Hz: input intake, players' movement,
  fencing, combat, `BoxHistory`, the arrows and the pearls, the player states (snapshot) and the
  saves asked as the app exits. Mobs, their AI and motion included, the minecarts and the dropped
  items stay at 20 Hz. `Time<Virtual>`'s max delta
  bounds the catch-up after a stall.
- `delta_ms` stays on the wire, derived from the number of the input alone
  (`fixed_step_ms(seq)`: 16, 17, 17 ms, 50 ms every 3 steps): the server never takes a client's
  word for it.
- The client steps its prediction in `Update` with its own accumulator (`SimClock`, at most 6
  steps a frame), not `FixedUpdate`, so that the keys and clicks of a frame that runs no step are
  latched (`LatchedInput`) and pressed for the next step instead of lost. The render alpha is
  `SimClock::alpha()`; the body is drawn `StepBack * (1 - alpha)` behind its last step, on top of
  `VisualErrorOffset`, both cleared by a `teleport_epoch` change. The packet of a frame carries
  the inputs of its steps and the last `INPUT_REDUNDANCY` unacknowledged before them: one upload
  a frame, not one a step.
- Sub-tick: `PlayerFrameInput::subtick_frac: u8` (0: no action). `remote_tick` is taken at the
  frame that runs the step; the server judges a blow at `remote_tick - (1 - subtick_frac / 256)`
  (`action_remote_tick`). Placing the ray between the previous and the current camera is not
  built: the ray is the input's camera.

## 2. Transport on renet (Phase 1)

renet (`bevy_renet` 5.0, renet 2.0) channels, by priority. `ConnectionConfig` lists the
server-to-client channels in this order, as renet spends an update's bytes in the listed order.

### Client to server

| Id | Name | Type | Carries |
|---|---|---|---|
| 0 | `CTS_INPUT_CHANNEL` | `Unreliable`, 60 Hz | `InputPacket` |
| 1 | `CTS_STANDARD_CHANNEL` | `ReliableOrdered`, resend 100 ms | control, chat, commands, `CachedChunks`, `ResendChunks`, everything else |
| 2 | `CTS_AUTH_CHANNEL` | `ReliableOrdered`, resend 150 ms | authentication |

```rust
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InputSeq(pub u32);      // monotonic per session, +1 per client fixed tick, wrap-safe compare

pub const INPUT_REDUNDANCY: u32 = 4;

pub struct InputPacket {
    pub latest_seq: InputSeq,
    /// The newest server tick whose snapshot the client has taken: lets the server delta-encode.
    pub ack_snapshot_tick: u32,
    /// The inputs `latest_seq - INPUT_REDUNDANCY ..= latest_seq`, oldest first.
    pub inputs: Vec<PlayerFrameInput>,
}
```

- Sent once per client fixed tick, **right after** the client's simulation step of that tick
  (not batched in a 20 Hz system), so a click leaves within the tick it happened.
- Redundancy: each input rides in five consecutive packets. At 10 % loss one input in 10^5 is
  lost, and a lost copy is made up one tick later, never a resend time later
  (`netcode_v2::redundant_unreliable_inputs_cover_losses_without_head_of_line_blocking`).
- `inventory_actions` stay in `PlayerFrameInput` (they are per input and replayed in order); a
  duplicate copy of an input is dropped by `InputSeq` before it is simulated.

### Server to client

| Id | Name | Type | Carries |
|---|---|---|---|
| 0 | `STC_SNAPSHOT_CHANNEL` | `Unreliable`, 60 Hz, first | `WorldSnapshot` |
| 1 | `STC_GAMEPLAY_CHANNEL` | `ReliableOrdered`, resend 90 ms | `BlockDeltas`, combat events, inventory / equipment / effect / mod deltas |
| 2 | `STC_STANDARD_CHANNEL` | `ReliableOrdered`, resend 100 ms | chat, UI, everything not listed elsewhere |
| 3 | `STC_AUTH_CHANNEL` | `ReliableOrdered`, resend 150 ms | auth, `Transfer`, `Dismissed` |
| 4 | `STC_CHUNK_DATA_CHANNEL` | `ReliableOrdered`, resend 250 ms, last | chunks, `ChunksUnchanged`, `ChunkUnloads`, heavy assets (`Content`, decorations) |

`STC_MOB_MOTION_CHANNEL` and `MobMotions` merge into the snapshot.

```rust
pub struct WorldSnapshot {
    pub server_tick: u32,
    /// The last input of this client simulated in or before `server_tick`.
    pub last_acked_input_seq: InputSeq,
    /// How many inputs of this client wait in its `ClientInputQueue`, signed against the
    /// target (§3): the client's clock nudge.
    pub input_buffer_margin: i8,
    /// The player's own authoritative state after `last_acked_input_seq`.
    pub local: MovementState,
    /// Every other entity in view, one clock, sorted by priority (distance, then recency of the
    /// last state sent), cut to the byte budget of the update.
    pub entities: Vec<EntityMotion>,
}

pub struct EntityMotion {
    pub id: NetEntityId,              // players, bots, mobs, projectiles, dropped items
    pub teleport_epoch: u16,          // +1 on every teleport/respawn/portal: the client snaps, never lerps across
    pub position: QuantizedVec3,      // 1/256 block, relative to the entity's chunk
    pub velocity: QuantizedVec3,
    pub yaw: u8, pub pitch: i8,
    pub pose: PoseBits,               // sneaking, swimming, gliding, guard, wind-up, footwork, seat…
    pub anim_tick: u16,               // the tick the current animation started, for render_tick sync
}
```

- `PlayerUpdate` is split: the movement part goes in `WorldSnapshot::local` and
  `entities`; inventory, open containers, health, air, food, effects, accessories go as
  deltas on `STC_GAMEPLAY_CHANNEL`, **only when they change**.
- An entity left out of a snapshot by the byte budget is sent first in the next one; one not
  sent for `SNAPSHOT_STALE_TICKS = 12` (200 ms) is promoted above distance.
- **Block deltas** leave the chunk channel: `BlockDeltas { chunk: IVec3, chunk_version: u32,
  ack_input_seq: Option<InputSeq>, cells: Vec<(u16, BlockData)> }`. A delta older than the
  `chunk_version` of a chunk the client has is dropped; a chunk arriving with a newer version
  replaces the deltas before it.
- **Combat events** on the gameplay channel: `PlayerStruck` with
  `melee::StruckKind` extended by `Dodged` and `Shielded` (beside today's `Parried` and
  `PerfectParry`), so no defence is ever silent (§4).
- **Chunk pacing:** the chunk channel's bytes per update adapt to RTT and loss (AIMD: +4 KiB
  per clean second, ×0.5 on a resend), between 8 KiB and today's `AVAILABLE_BYTES_PER_TICK`.

## 3. Authoritative server and prediction (Phase 3)

### `ClientInputQueue`

Per client, a jitter buffer of inputs by `InputSeq` (`server/src/network/input_queue.rs`, new).

- Each real-time tick consumes **exactly one** input per client: the next `InputSeq`. A client
  that sends faster only fills the queue; it never moves faster (structural anti-speedhack,
  replaces `MAX_INPUTS_PER_TICK` as the movement bound).
- Missing input at its tick: the server repeats the last input's held keys with no new press
  (no click, no cast, no inventory action) and marks the tick `predicted`; the real input,
  arriving late, is dropped.
- Target depth `INPUT_BUFFER_TARGET = 2` ticks, plus the measured jitter. The snapshot's
  `input_buffer_margin = depth - target`; the client shifts its fixed clock by ±1 % until the
  margin is 0 (it never jumps). Queue cap: 16 ticks; over it, the oldest are dropped.
- As built (the 60/20 Hz lot): the target is a fixed 2 ticks, no measured jitter on top. The
  cap is `MAX_BUFFERED_INPUTS = 16`: a slow client's frame and its cushion. A missing input is
  made up for `MAX_COAST_TICKS = 3` ticks, then the client stops until its next input. A
  dropped input (late, or over the cap) is not lost whole: its presses (glide, fly), clicks,
  inventory actions, cast and the `remote_tick` of its first action ride the next input taken.
  The margin is the lowest depth of the last `MARGIN_WINDOW_TICKS = 30` takes against the
  target, not the depth of the last one: a client at 15 fps sends the 4 steps of a frame at
  once, its queue goes from 4 to 1 between two frames, and the depth of one tick or another
  would let its clock be while a frame a little late starves the queue. The clock runs 1.5 %
  faster under a negative margin and 1.5 % slower from a margin of 2, else at 1: the cushion it
  settles on is the target at the lowest, the jitter of the network and of the client's frames
  on top. Unnumbered inputs (`seq` 0, the tests') are taken at the pace of real time.
  `OwnMotion::input_buffer_margin: i8` carries the margin.
- As built, on the client (`SimClock`): an input made up takes the number of one of the
  client's, which comes late and is dropped, and the client sends one a tick, so it would stay
  late by as many ticks. A frame longer than `MAX_STEPS_PER_FRAME = 6` steps first runs the
  time it overran by, `MAX_COAST_TICKS` steps at most, as the server makes them up (the last
  input's held keys and camera, nothing done once), and sends them: they are the server's
  made-up inputs, or taken as real ones when its cushion held. Only the time past those is
  dropped, as the server leaves the player still meanwhile. Each input the server says it made
  up (`OwnMotion::inputs_made_up`) runs one step more at the next frame, at once rather than
  through the nudge's seconds, during which the first inputs of every frame of a slow client
  would be made up and their keys lost.
- A made-up input is acknowledged before what it did once is played. `OwnMotion::inputs_made_up`
  counts those in a row, `OwnInventory::seq` leaves them out, and the client replays its
  inventory actions and consumption from the last input taken (`OwnMotion::applied_seq`), so
  that a click on a slot is never taken back while it waits.

### Symmetric simulation

- One order, in `fencing::step_player`, for client and server: guard/parry state, then the
  blow's swing, then the dash, then movement. `Player::fencing_stepped` goes: the server calls
  `simulate_player_movement` with the same input the client simulated.
- `combat::interact` **never rewrites the input** the movement uses. What it refuses (a blow on
  no one, a trade, a leash) is reported as an event; the input the movement simulates is the
  input received. The `rest` return value and `tie_to_post`'s rewritten input go: a click
  `interact`, `tie_to_post` or the rod took is only kept from the block interaction
  (`TakenClicks`).
- Teleports, respawns and transfers keep `spellbook`, `combat` and `forbidden_moves`
  (`Player::set_movement_state` callers and `world/home.rs::respawn` audited for each). They
  start from `Player::movement_state()` (`MovementState::teleported`), never from
  `..Default::default()`, and keep `in_storm`, `pearl_cooldown_ms` and `spellbook.known` too.
- `MovementState::teleport_epoch: u16` is bumped by `/tp`, the mods' `teleport_feet`, the fall
  out of the world, the respawn, the pearl and a portal crossing.
- `MovementState::approx_eq(&self, other) -> bool`: every continuous value (position,
  velocity, fall distance, ether, posture, rope length) within `STATE_EPSILON = 1e-3`, every
  discrete field equal. Reconciliation compares with it, not with `==`.
- Phase 1A brought this section forward on today's transport: `PlayerFrameInput::seq` (from 1,
  strictly increasing; 0 is never dropped) and `PlayerUpdateEvent::last_ack_seq`; the server
  drops a `seq` at or under `Player::last_input_seq`, and the client acknowledges and replays
  by `seq`, never by `time_ms`.

### Correction smoothing

- On a mismatch the client replays from the server's state, then puts the difference between
  the old and new predicted position in `VisualErrorOffset` (a client component), drawn on top
  and decayed by `exp(-dt / 0.045 s)`; once its `length_squared` is under `1e-8` it is dropped.
  The body and the camera are drawn at position + offset; the simulation and the raycasts use
  the logical position.
- A change of `teleport_epoch` (a portal crossing bumps it), or an error over 4 blocks, clears
  the offset: a teleport snaps.

## 4. Interpolation and hybrid combat (Phase 4)

### Unified interpolation

- One `RemoteClock` for every remote entity (players, bots, mobs, projectiles, dropped items):
  a PLL on the snapshot arrival times, its delay `max(2 ticks at 60 Hz = 33 ms, 3 × jitter
  p95)`, lowered or raised by at most 1 ms per 100 ms. `MobMotions`' own clock goes.
- Each entity keeps a ring of 64 `EntityMotion` (about 1 s) and is drawn at `render_tick`
  between the two states around it; pose and animation are sampled at the same `render_tick`
  (`anim_tick`), so a swing is drawn where its striker was.
- The Bed Wars fireball becomes a projectile entity (`modapi` call `spawn_projectile`), drawn
  and rewound as any projectile.

### As built (amended with the Phase 4 interpolation lot)

- `RemoteClock` (`client/src/player/interpolation.rs`) is a second-order loop on the arrivals of
  the snapshot channel (`PlayerSnapshot`, `MobMotions`, `ItemMotions`, observed as they are
  read, not the reliable messages a resend holds back): its phase is pulled toward each arrival
  both ways (3 /s, at most 0.1 tick an update, so the time drawn never steps back) and its rate
  learns the server's (2.25 /s², 48 to 72 ticks a second), so a server at 58 TPS keeps the
  buffer full. Of the updates read in one frame only the newest counts; one more than 1 s off
  resets it.
- The delay is `clamp(2 ticks + 2.5 × (jitter − 5.5 ms), 2 ticks, 120 ms)`, the jitter an EMA
  (gain 1/16, RFC 3550) of the difference between the spacing of the arrivals and of their
  ticks, less the part of a frame that reading once a frame adds by itself. It rises by 50 ms a
  second at most and relaxes by 10 ms a second (not the 1 ms per 100 ms of the plan): 33 ms on a
  clean network. `RemoteClock::render_tick(now)` and `interpolation_delay_secs()` are the one
  timeline of the players, the bots, the mobs, the projectiles and the dropped items.
- `PlayerFrameInput::interpolation_ms: u8` tells the server the client's delay with each input,
  and the rewind cap counts it (`rewind_cap_secs(rtt, interpolation_ms)`, clamped to the
  client's bounds) instead of a fixed 33 ms.
- `PlayerSnapshot` carries a compact `PlayerMotion` of the others, not their whole
  `MovementState`: position, a smallest-three `PackedRotation` (u32), `teleport_epoch: u16` and a
  `RemotePose` (`PoseFlags` bits, gravity, velocity, footwork, bow draw, combat, riding,
  fencing, seat, rest, eating, parries, hand uses). Each remote player keeps a `Track` of 64
  snapshots; the pose of the snapshot at or before `render_tick` is applied to its `Player`, so
  its model, stance, blows and footsteps are those of the body drawn. A new `teleport_epoch`
  clears the track and snaps (a portal two blocks away included); the speed heuristic is gone,
  a jump past 64 blocks still snaps.
- Mobs and dropped items keep a `Track<Placement>` on the same clock and wait at their last
  state rather than extrapolate; a change of `passes` snaps. The mob messages and the dropped
  items' are stamped with `RealtimeTick`. The projectiles' motions (arrows, bolts, pearls,
  fireballs) go at every real-time tick (`broadcast_projectiles_system` between the world
  ticks); `MobRemoved(id, Option<MobEnd>)` carries where a projectile landed, which the client
  draws it on to before it goes. A remote player carried on a mount sits on the mount drawn; a
  driver has its mount drawn under it.
- Dropped items: `DroppedItemsUpdate` (reliable) carries the spawns, the changes, the removals
  and each item once it comes to rest; their motions go in `ItemMotions` (appended variant, the
  snapshot channel).
- The fireball is `MobKind::Fireball` (appended), launched by the mods with
  `mobs.launch-fireball(owner, at, velocity, life)` and read with `mobs.fireball(mob)` (where,
  and whether it burst, kept a second); the server flies it at 60 Hz and bursts it on a block or
  a player (not its owner for 3 ticks, nor a `damage_immune` one), and the mod makes its blast.
  It is not rewound: a fireball is slow and large.

### `WorldHistory` lag compensation

Replaces `BoxHistory` (`server/src/mob/rewind.rs`).

- The boxes of players **and mobs** at every real-time tick, `WORLD_HISTORY_TICKS = 16` ticks
  (267 ms) plus the sub-tick: a claim is lerped between the two ticks around
  `remote_tick + subtick`.
- Cap per client: `(RTT + interpolation delay + 30 ms).clamp(100 ms, 250 ms)`, from the
  measured RTT (renet's, kept in `RoundTrips`), 250 ms while none is measured, not a fixed
  `REWIND_CAP_TICKS`. Phase 1A applies it to `BoxHistory`.
- Open point: the formula leaves out the server's wait for the input, up to one tick. At 20 Hz
  (50 ms) the strafing scenario's refusals at 150 ms rise from 7.5 % (300 ms cap) to 21.7 %;
  at 60 Hz (Phase 2) the wait falls to 17 ms. If Phase 4 still misses its 3 %, add one tick to
  the cap or raise its top to 300 ms.
- Settled with the input queue: the cap adds the wait in it, `INPUT_BUFFER_TARGET` real-time
  ticks (33 ms): `(RTT + interpolation delay + 33 ms + 30 ms).clamp(100 ms, 250 ms)`. The duels
  over the queue measure 0 % refused at every row, 150 ms with 30 ms of jitter and 2 % loss
  included. `BoxHistory` keeps 30 real-time ticks (500 ms); a box that moves more than
  100 / 60 blocks in a tick is a teleport.
- Projectiles fired by a lagged client are fast-forwarded by its one-way delay (capped like the
  rewind) at spawn.
- `PRESENT_LEEWAY = 1.0` goes. The ray starts at the server-computed eye (`standing_eyes()` of
  the player's state after the input's previous tick); a client-told eye is taken at most
  `EYE_LEEWAY = 0.5` block from it. The only present-time test is a wall between striker and
  target in the present world.

### Hybrid Overwatch combat

- **Geometry favours the shooter:** whether the blow's ray met the target's box is judged in the
  rewound world.
- **Active defences favour the defender, at server present:** `guard`, `perfect_parry`,
  `dodge`, `tech` and a spawn shield (`Player::damage_immune`, not saved; for the games to set)
  are judged in the target's state at the tick the blow lands, not rewound: a defence the
  target raised before the blow reached the server holds.
- **No silent refusal:** every blow the server sees but does not land sends a
  `PlayerStruck` with its kind (`Dodged`, `Parried`, `PerfectParry`, `Shielded`) to the striker
  and the target. `Dodged` and `Shielded` are appended to `StruckKind`; a shielded target takes
  no damage, push or hitstun.
- `send_strikes_system` runs after `broadcast_player_updates_system`, so a blow's update and its
  `PlayerStruck` leave in one order.

### Bots

- `bot_ai::blunders` rolls once per decision, not per tick: the roll is keyed by
  `(bot, decision salt, decision window)` and held for the window (hysteresis); a target is
  switched only when another is nearer by 25 %.
- A bot perceives its foes through `WorldHistory` at `now - perception`, as a client sees them
  late, not at present: `perception = 0.45 × BotStyle::reaction_ms`, clamped to 100–150 ms (0
  for an exact bot). Phase 1A reads `BoxHistory` the same way.

## 5. Voxel sync (Phase 5)

- `BlockData::breaking_progress` leaves the chunk: a `MiningProgress` overlay
  (`HashMap<IVec3, (PlayerId, u8)>` on the server, broadcast as deltas on the gameplay
  channel, cleared on break or after 1 s without a hit). `BlockData` loses a byte; the save
  format reads the old field and ignores it (`server/src/world/legacy.rs`).
- The input carries what the client aimed at: `PlayerFrameInput::target: Option<(IVec3,
  Face)>`. The server re-raycasts and accepts the client's cell when it is within one cell of its
  own hit and within reach (favour the player within the same rewind cap); otherwise it refuses
  and the delta says so.
- **`BlockPredictionLedger`** (client): each predicted edit is stored by its `InputSeq` with the
  block before it. A `BlockDeltas` whose `ack_input_seq` is at or after the edit's seq confirms or
  reverts it; an edit whose seq the snapshot acknowledged with no delta for its cell is reverted.
  No predicted block survives its acknowledgement: zero ghost blocks.
- The inventory reconciliation replays, on top of the server's inventory, the item consumption
  of the predicted edits not acknowledged yet (a placed block, a used item), so the hotbar count
  does not flicker.
- Bed Wars' protected zones (`common::protected`) are replicated to the client (a mod-declared
  region set), so a placement there is refused by the prediction, never placed then reverted.

### As built (amended with the Phase 5 lot)

**One history for every rewind (§4 closed).** `WorldHistory` (`server/src/mob/rewind.rs`)
replaced `BoxHistory`: the boxes of the players at the end of each of the last
`HISTORY_TICKS = 30` real-time ticks (500 ms) and of each mob awake at each world tick (20 Hz,
the ticks mobs move at), the very states the clients draw. A claim is lerped between the two
samples around `action_remote_tick` (the input's `remote_tick` placed back at its click by
`subtick_frac`), so a blow at 60 Hz is judged between world ticks against a mob too. Nothing
goes back across a teleport: a player's `teleport_epoch`, a mob's `passes` through a portal, or
a move faster than the clients would draw. The cap is the client's (`rewind_cap_ticks`), as
settled in §4. Melee (`combat::foes`, PvP and player against mob) and the bots' perception
read it.

**Shots flown ahead.** Each input notes what its client saw (`ShooterView { seen, cap_ticks,
lead_secs }`, `WorldHistory::note_view`), `lead_secs = fast_forward_secs(rtt) =
min(RTT / 2, MAX_FAST_FORWARD_SECS = 120 ms)` (0 for a bot or a client with no RTT yet). Once
every input of the tick is simulated, each arrow shot and dagger thrown is flown ahead by its
shooter's `lead_secs` in substeps of at most one real-time tick (`arrow::fast_forward`), each
substep against the boxes the shooter saw at `seen + elapsed` (`seen_box`, `seen_mob_box`): an
arrow that hit on its way is no mob, it only lands its blow. A fireball a mod launches for a
player (`fireball::launch`) is flown ahead the same way from its owner's view (`view_of`) and
may burst on its way (the burst is kept as any). Past the fast-forward, projectiles fly at
present.

**Mining decoupled from the blocks.** The cracks are an overlay of the chunks,
`MiningCracks` in `ChunkMap` (`shared/src/world/mining.rs`): `Crack { progress, miner }` by cell,
laid only on a block that stands and gone with it, with its own change log
(`take_changed_cracks`, each change with the crack before). A hit changes no block, so it sends
no block update, re-meshes a chunk only when the crack changes stage, and no late block update
resurrects a block or puts a crack back. The server sends the changes as
`ServerToClientMessage::BlockCracks(Vec<BlockCrack { position, progress, miner }>)` (appended,
gameplay channel, chunks the client has), and mends idle cracks in the overlay
(`server/src/world/cracks.rs`: 0.5 s, then a stage at a time over at most 2 s, the miner kept).
Not the plan's `HashMap<IVec3, (PlayerId, u8)>` on the server alone: the client holds the same
overlay, which its mesher reads. `BlockData::breaking_progress` stays, always 0 in a live
world, for the formats that carry it (chunk files, RON saves, the wire): old saves load as
before and their value is ignored, so no `legacy.rs` reader was needed. A client predicts the
cracks of its own player and never applies the server's cracks of a block its player hit within
`LIVE_CRACK_SEQS = 30` inputs (older than its own), nor any crack of a cell with a pending edit
or of air.

**`BlockPredictionLedger`** (`client/src/world/prediction.rs`). The plan's re-raycast of a
client-told `target` was not built: the server raycasts itself, and settles any disagreement
through the ledger.

- An input whose prediction changed a block names its cell (`PlayerFrameInput::predicted_block`,
  the last fixed step of the frame; `ClientInputQueue` keeps it through a salvaged or made-up
  input). The server touches that cell once it simulated the input, whatever it did there
  (`ChunkMap::touch_block` in `simulate_player_block_interactions`): accepted, refused, another
  face, a mob in the way, a block the client did not know of.
- `ServerToClientMessage::BlockUpdates` is now `BlockUpdates { ack_input_seq, updates }`: the
  last input of the receiving player the server simulated (`last_input_seq`). They go at every
  real-time tick, cracks included (`broadcast_block_changes_system`), with the snapshot that
  acknowledges the input: a refused block goes as its item comes back. They read a log of their
  own (`ChunkMap::take_unsent_blocks`, `take_unsent_cracks`); the world's systems read the
  other one, emptied at the world rate by `broadcast_world_state`.
- The ledger records each predicted cell with the seq of the last input that changed it. An
  update of a pending cell while `ack_input_seq` is older is stale: held, never drawn. Once
  `ack_input_seq` reaches the edit, the cell is settled: the held update, then the batch, are
  applied. A refused edit is undone within a round trip; no predicted block outlives its
  acknowledgement. An edit the server never restated (its input lost and made up) is given up
  `GIVE_UP_SEQS = 120` inputs past the acknowledged seq.
- A settled cell whose block changed against the prediction and touches the player's box sets a
  reconcile flag: the next `OwnMotion` replays the movement even when its state matches
  (`reconcile_prediction(..., settled)`), so a player standing on a refused block falls at once.
- The cadence of the placements follows the server: `OwnMotion::place_wait_ms`
  (`place_wait_to_wire`, `u16::MAX` = until release) is compared with the wait the client
  predicted after that input (`predicted_place_wait`, last step of a frame); on a mismatch the
  client shifts its current wait by the difference, once per input (`align_place_wait`).

**Inventory consumption replay.** The client notes what the prediction of each frame used up
(`shared/src/players/consumption.rs`: `Consumption { slot, item, count, left }`, from
`consumed_since`, on the first step of the frame, client only, not on the wire) and, on each
`OwnMotion`, replays the consumption of the inputs not acknowledged yet on the server's
inventory before the inventory actions: placing a stack faster than a round trip never shows a
count come back, nor predicts a block past an empty stack. Bow arrows are not predicted, so not
replayed.

**Bed Wars protected zones.** No new mod-declared region set: the pack gives each player its
build zones as the build zone of the map of the round minus its protected boxes
(`common::allowed_zones`, `protected_boxes` minus by slabs, the tallest first: 101 boxes on each
map of eight bases, both stalls of each base kept free) through the existing `set-build-zones`,
which the client's prediction already reads (`Player::may_build_at`): a placement at a spawn, a
shop or a generator is refused by the prediction, never placed then reverted. The host's cap
(`BUILD_ZONES`) went from 32 to 128 boxes.

**Tests.** `server/src/mob/arrow.rs` and `fireball.rs` (a lagged shooter's shot starts its
one-way delay ahead and hits a strafing player, or a mob between world ticks, where it was seen;
the same shot judged at present misses), `rewind.rs` (mobs, teleports, passes),
`client/src/world/prediction.rs` (the ledger, and a lagged harness at 100 ms where a mined block
never steps back nor comes back, and a block placed against one the server no longer has is
taken back within a round trip), `client/src/player/update.rs` (the last blocks of a stack
placed within a round trip never come back; the wait follows the server's),
`server/src/world/cracks.rs`, `server/tests/session.rs` (cracks then one update, never a whole
chunk; mending sends cracks only), `server/tests/bedwars_pack.rs` (protected cells refused by
`may_build_at`) and the Bed Wars `common` tests (the zones are the build zone but the protected
cells).

## Final architecture

What netcode v2 leaves, end to end:

- **Clocks.** Players, combat and projectiles at 60 Hz (`REALTIME_TICKS_PER_SECOND`); the world
  (mobs' AI and motion, liquids, growth, chunks) at 20 Hz, one world tick every
  `WORLD_TICK_RATIO = 3` real-time ticks. The client predicts its player at a fixed 60 Hz step
  and draws between steps (render alpha).
- **Inputs.** One `PlayerFrameInput` per fixed step, keyed by `InputSeq`, sent unreliably with
  redundancy, its click placed within the step by `subtick_frac`, carrying the client's
  `remote_tick`, `interpolation_ms` and `predicted_block`. The server takes them from
  `ClientInputQueue` (a small buffer, the client's clock nudged to keep it, lost inputs salvaged
  or made up), one per tick, simulated with the client's very code (symmetric step).
- **Own player.** `OwnMotion` acknowledges the last seq; the client replays its unacknowledged
  inputs on top of the server's state when it differs past `approx_eq` (or when a settled block
  edit touches it), smoothing the error away (`VisualErrorOffset`), snapping on a
  `teleport_epoch`. The inventory replays the unacknowledged consumption; the placement wait
  follows the server's.
- **Others.** One `RemoteClock` for players, bots, mobs, projectiles and dropped items, drawn
  between snapshots a small adaptive delay behind (33 ms on a clean network).
- **Lag compensation.** `WorldHistory`: the geometry of a blow is judged where its striker saw
  its target (players and mobs, sub-tick, capped by the client's RTT), its defences at present
  (`Dodged`, `Parried`, `Shielded` told, never a silent refusal); arrows, daggers and fireballs
  of a lagged shooter are flown ahead by its one-way delay against the boxes it saw. Bots
  perceive through the same history.
- **Blocks.** Cracks are an overlay, sent on their own; block updates go on the gameplay
  channel, ordered against their chunk by generation and stamped with the input they
  acknowledge; the client's `BlockPredictionLedger` holds stale news of its own edits and
  settles them on acknowledgement: no ghost block, no block resurrected, no crack stepping back.
  Mods restrict building through build zones the prediction knows.

## Protocol

- `PROTOCOL_ID` (`crates/protocol/src/lib.rs`) went **141 → 143** in Phase 1A, inside the
  branch: the number after main's 142 (`ZoneGravity::Outward`), taken on the rebase over it.
  The later phases change the wire format without bumping it again. If `main` moves past 142
  before the merge, the commit that merges `feat/netcode-v2` takes the number after main's
  (`CLAUDE.md`, Git).
- No compatibility with older clients: a 141 or 142 client is refused by the handshake as
  today.

## Test harness

`server/tests/netcode_v2.rs` (`cargo test -p server --test it netcode_v2::`):

- `NetPipe<T>`: a seeded one-way path, `PipeConfig { owd_ms, jitter_ms, loss_pct, reorder,
  delivery }` with `Delivery::Unreliable` or `Delivery::ReliableOrdered { resend_ms }`
  (head-of-line blocking modelled). Its own tests pin delivery, determinism, loss, jitter and
  reordering.
- Mirrors of the client's `RemoteClock` (`ClientClock`) and `RemoteMotion` (`Track`), and a
  client prediction running `simulate_player_movement` on a copy of the world.
- Scenarios over the pipes against `server::testing::tick_app`:

| Test | Measures | Strict from |
|---|---|---|
| `redundant_unreliable_inputs_cover_losses_without_head_of_line_blocking` | missing inputs and p99 delay: redundant ×5 unreliable vs single vs reliable ordered | Phase 0 (model) |
| `strafing_hitreg_under_jitter_and_loss_is_measured` | blows seen on screen and refused, strafing target, 0 to 150 ms with jitter and loss | Phase 4: < 3 % at every row |
| `knockback_combo_hitreg_is_measured` | the same during a sprinted knockback combo | Phase 4: < 3 % |
| `movement_reconciliation_over_the_pipes_is_measured` | acks, mispredictions, worst error, end drift | strict today: zero mismatches on a flat floor, kept through Phases 2 and 3 |
| `block_edits_over_the_pipes_are_measured` | click → confirmation and break latencies | Phase 5: ledger confirmation in one RTT, zero ghost (pinned by the lagged harness of `client/src/world/prediction.rs`) |

Each phase switches its scenarios' pipes to its channels (Phase 1: inputs `Unreliable` with
redundancy, snapshots `Unreliable`) and its clocks to `REALTIME_TPS`, then tightens the
assertions in the column above. Until then, the assertions only guard today's baseline.

## Phases

| Phase | Lot | Closes |
|---|---|---|
| 0 | This file, `server/tests/netcode_v2.rs` | — |
| 1A | `seq` acks, symmetric step, `approx_eq`, `teleport_epoch`, `VisualErrorOffset`, RTT rewind cap, `Dodged`/`Shielded`, bot perception, on today's transport | §3 and §4 in part |
| 1 | Channels, `InputSeq`, `InputPacket`, `WorldSnapshot`, gameplay channel, chunk pacing | §2 |
| 2 | 60/20 Hz sets, client fixed-step prediction, sub-tick, render alpha | §1 |
| 3 | `ClientInputQueue`, clock nudging, symmetric step, `approx_eq`, `VisualErrorOffset`, `teleport_epoch` | §3 |
| 4 | Unified `RemoteClock`, `WorldHistory`, hybrid combat events, bots, fireball entity | §4 |
| 5 | `MiningProgress`, `BlockPredictionLedger`, inventory replay, protected zones | §5 |
| merge | `PROTOCOL_ID` past main's if needed, `CHANGELOG.txt` entry | Protocol |
