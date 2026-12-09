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
  cap is `MAX_BUFFERED_INPUTS = 10`. A missing input is made up for `MAX_COAST_TICKS = 3` ticks,
  then the client stops until its next input. A dropped input (late, or over the cap) is not
  lost whole: its presses (glide, fly), clicks, inventory actions, cast and the `remote_tick`
  of its first action ride the next input taken. The clock runs 1.5 % faster under a negative
  margin and 1.5 % slower from a margin of 2, else at 1: the network's jitter moves the margin
  by one without a nudge. Unnumbered inputs (`seq` 0, the tests') are taken at the pace of real
  time. `OwnMotion::input_buffer_margin: i8` carries the margin.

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
| `block_edits_over_the_pipes_are_measured` | click → confirmation and break latencies | Phase 5: ledger confirmation in one RTT, zero ghost |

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
