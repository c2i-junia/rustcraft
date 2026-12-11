# Electricity

Status: design, 2026-12-11, on `feat/electricity`. Ordered by the owner on 2026-12-11: a study
(the vision artifact "La Fée Électricité") and a playable proof of concept, ideally ready to
merge.

Electrical energy in Rustcraft: produced by generators, stored in batteries, carried by cables
and overhead lines, and used by machines. Close prior art in block games: IndustrialCraft 2,
Mekanism, Immersive Engineering, Create (Minecraft mods); Factorio and Satisfactory for the
network model and its readability.

## Why

The owner's words: energy must "exist in Rustcraft, be produced, stored and used by machines";
the first uses are left to the designer, and it will later be the base of **space
exploration** (`docs/rfcs/space-floating.md`, the study "Franchir la Voûte"): ships, moon bases,
air generators and life support all need an energy that is not a furnace fuel.

So electricity is a **foundation** before it is a feature: one energy model that any machine,
present or future, plugs into in the same way. The first machines are chosen to make it fun
right away: taming the wind, the sun, the water and the storms, automating smelting and mining,
and defending a base at night.

## Goals

- One model for every device: a block is a conductor, a producer, a storage or a consumer, and
  joins the network of the electrical blocks it touches.
- Production from the world itself: burning fuel, sunlight, wind at height, moving water,
  lightning. Where a base is built decides what it can run.
- A network the player can read: a multimeter shows what is made, asked, delivered and stored,
  and why a device does not run.
- Long distances: poles and overhead lines carry power from a wind ridge or a waterfall to a
  base.
- A bridge to the signal: the signal switches devices and breakers, a gauge reads a battery.
- Survival: every block is crafted from existing materials (copper first).
- Multiplayer from the start: the server simulates, clients draw.
- Built so that vehicles (on-board networks) and space (bases, ships, air) plug in later
  without a new model.

## Non-goals (v1)

- Voltage, current, resistance, losses, overloads, burnt machines (approach C below).
- Priorities between consumers (all are served alike); a breaker is the player's priority tool.
- Charged items (electric tools, armour, item batteries): the energy lives in blocks only.
- Electric lights beyond the signal's lamp; teleporters, elevators, force fields (see Vision).
- On-board networks of vehicles and the mods' API for power: designed here, built last if time
  allows (lots 7 and 8).
- Networks across unloaded chunks: only loaded blocks take part, as for the signal.

## Anti-goals

- A punishing system: nothing explodes, catches fire or breaks because of a wiring mistake.
- An opaque one: a device that does not run always says why (multimeter status).
- A server that stalls: the work of a tick is bounded, the cost grows with devices, not with
  cable length.
- Block updates every tick: energy amounts never live in `BlockData::level`; only coarse
  visual stages do, with hysteresis.

## Approaches considered

| | Approach | Trade-off | Verdict |
|---|---|---|---|
| A | **Networks solved at once.** Touching electrical blocks form a network, rebuilt only when one of its blocks changes; each tick a balance: production to consumers, surplus to batteries, shortage from batteries, then an equal slowdown. | Cost per device not per cable; a clear balance to show; runs on any `ChunkMap` (vehicle grids). No cable physics. | **Chosen.** |
| B | **Neighbour to neighbour transfer** (Forge Energy / RF): each block holds a buffer and pushes to its neighbours. | Local and simple, but every cable costs every tick, energy crawls along long lines, no network balance to show; big bases lag. | Rejected. |
| C | **A real circuit** (voltage, current, resistance; Electrical Age): Kirchhoff per network. | Realistic and deep for engineers; heavy to solve, hard to read, punishing. | Rejected: against "fun first". |

The owner left the how to the designer ("libre et créatif"); A was announced and not objected to.

## Decisions

| | Decision | Why |
|---|---|---|
| D1 | A system **separate from the signal**: own blocks (`electricity.ron`), own code (`shared/src/world/power/`, `server/src/world/power/`, `client/src/world/power/`), own module `rustcraft:electricity`. | The owner's answer. The signal is information (0–15, nothing consumed); electricity is energy. Existing machines keep working. |
| D2 | Approach A, in `shared`, generic over a `&mut ChunkMap`. | The same code will run a vehicle's grid (its own `ChunkMap`) and a ship's. |
| D3 | Players read **W** (power) and **J** (energy) with k/M prefixes; the engine counts integer **millijoules** (`u64`) per world tick (20 Hz). Content gives W and kJ. | Real units scale to space later; integers make the balance exact and saving lossless; mJ keep a 4 W panel at dawn above zero (200 mJ a tick). |
| D4 | Everything electrical that touches connects, through all six faces: cable to cable, cable to device, device to device. An open breaker connects nothing. | No orientation to get wrong; solar arrays and battery walls connect by being built. |
| D5 | Per-device state (stored energy, work done, drill depth, timers) in a new `Held<PowerCell>` store of `ChunkMap`, saved per chunk in `<world>/power/x_y_z.bin` like the furnaces. The generator's fuel and the induction furnace's items use the existing `Furnace` store, as the alembic does. | Funnels, the furnace dialog and the saving of items work unchanged; the network itself is never saved, it is rebuilt from the blocks. |
| D6 | Visual state in `level` bits only at coarse stages with hysteresis (a cable live, a battery's bars, a breaker open); lit variants as separate block ids (`lit_combustion_generator`, `lit_induction_furnace`) like `LitFurnace`, for their light. | Each `level` change re-meshes a chunk and wakes the signal (`client/src/world/rendering/render.rs`). |
| D7 | Rotors (wind turbine, water wheel) are drawn by the client as entities near the camera, turning at a speed the client computes itself from the same pure functions as the server (wind of the weather, time and place; water around the wheel). | No message and no block update to make a rotor turn. Model: `client/src/world/crystals.rs`. |
| D8 | Overhead lines are world state like ziplines (`ChunkMap::power_lines`, saved in `world.ron`, sent whole on change and on join). | The zipline pattern exists, is tested, and draws a sagging cable. |
| D9 | Lightning rods take the strikes drawn near them (`server/src/world/weather.rs`, after `draw_strike`). | Strikes today land 16–160 blocks from a random player and do nothing; a rod makes them a resource and a spectacle. |
| D10 | New messages go through the `Feature` envelope (`FeatureCodec`, feature `power`), one file in `crates/protocol/changes/`. | The rule for new built-in features (`shared/src/features.rs`). |
| D11 | The signal stops a producer or a machine that receives it, as it stops a funnel; a gauge reads a battery as it reads a chest. | One mental model for automation, already learnt by players. |
| D12 | Existing worlds: a manifest migration turns `rustcraft:electricity` on in every world that has `rustcraft:engineering` on (owner's point, default taken until answered). | The owner tries a change in an existing save with `just play`; electricity adds blocks and recipes and changes nothing already built. The drill digs no more than TNT may. |

## The model

### Data (`shared/src/world/power/`)

- `kinds.rs`: `PowerKind` (Cable, Pole, Breaker, Generator, Solar, Wind, WaterWheel, Rod,
  Battery, Induction, Drill, Tesla) and its `Role` (Conductor, Producer, Storage, Consumer).
  `BlockId::power() -> Option<PowerKind>`, as `BlockId::signal()`. The lit variants map to the
  same kind.
- `specs.rs`: the numbers of each kind (rated power, capacity, rates, costs), read from the
  blocks' `power: (...)` field in `assets/content/rustcraft/electricity.ron` (a new optional
  field of the block schema, as `density`), converted to mJ per tick at load. Defaults in Rust
  for a block without it.
- `cell.rs`: `PowerCell { energy: u64, work: u64, depth: u16, timer: u16 }` (mJ held; mJ spent
  on the current job; the drill's layer; a countdown), the `Held<PowerCell>` store and its
  `Stored` impl (`server/src/world/container_files.rs`), created on placement, removed with the
  block (the three sites `set_block`, `remove_block`, `remove_chunk`).
- `net.rs`: `PowerSim`, the networks (`Net { nodes, producers, storages, consumers, chunks }`),
  the node index (`HashMap<IVec3, NetId>`), the dirty seeds, the rebuild and the balance. Pure
  logic, unit-tested without a server.
- `world.rs`: the conditions of the world a producer reads (`sun_factor`, `wind_factor`,
  `water_score`, `sees_sky` with a cache), pure functions shared with the client (D7).
- `lines.rs`: `PowerLine { a: IVec3, b: IVec3 }`, the rules of stringing (reach, sight, at most
  four per pole), as `shared/src/world/zipline.rs`.

### Networks

A node is a loaded block whose `power()` is some, except an open breaker. Two nodes are linked
when they share a face, or when an overhead line joins two poles whose blocks are both loaded.
A network is a connected set of nodes.

- The sim keeps the index of nodes to networks. A block changed in the tick
  (`ChunkMap::changed_blocks`, read without draining, sorted), a chunk loaded
  (every chunk when `keeps_loaded_chunks` is false; the chunks loaded since: the signal drains
  `take_loaded_chunks` before the power system runs, so the map gets a second log of loaded
  chunks for the power sim rather than a reordering), a line strung or
  cut, or a breaker that opened or closed marks seeds: the position and its six neighbours. The
  networks holding a seed are dissolved and their nodes flooded again into new networks.
- There is no unload hook (`server/src/world/unload.rs`): once a second the sim checks the
  chunks each network spans (`Net::chunks`) and rebuilds a network one of whose chunks is gone.
- Budget: a rebuild visits at most `MAX_REBUILD_NODES` (65 536) nodes a tick; seeds left wait
  for the next tick (their networks count as dead meanwhile). A network larger than
  `MAX_NET_NODES` (32 768) is marked too big: nothing flows, the multimeter says so.
- Everything is in a fixed order (sorted seeds, BTree where order shows), so a base behaves the
  same each time.

### The balance (each world tick, per network)

1. Each producer offers what it can this tick (`offer`): a solar panel its sunlight, a turbine
   its wind, a wheel its water, a generator its rated power if it has fuel burning or a fuel to
   light. A producer or a consumer that receives the signal (`signal::power_at > 0`) is stopped:
   it offers and asks nothing.
2. Each consumer asks what it needs this tick (`want`): nothing when idle (nothing to cook, no
   target, a full container).
3. Each battery can give `min(rate, energy)` and take `min(rate, capacity - energy)`.
4. Renewables first: the free producers (solar, wind, water) give before the generators, which
   only burn for what is left to cover. Then:
   - if the offer covers the demand: every consumer gets its want; the surplus charges the
     batteries, shared in proportion to what each can take; the rest of the free energy is lost
     (a turbine keeps turning), and a generator burns only for what was used;
   - if not: the batteries cover the deficit, shared in proportion to what each can give; if
     still short, every consumer gets the same share of its want (the **satisfaction**), and
     works that much slower.
5. Shares are integers split by the largest remainder in node order, so that no millijoule is
   created or lost: produced = consumed + charged (+ lost free energy, reported as such).

A lightning strike on a rod is not part of the tick's balance: its energy goes straight into
the batteries of the rod's network, beyond their rate, up to their capacity; the rest is lost.

The sim keeps, per network, the averages of the last second (offer, demand, delivered, charged,
discharged, satisfaction) for the multimeter, and per device its rate of the last second and its
status.

### Statuses

Every device has a status the multimeter shows (and the Codex explains): Working, Idle,
Starved (satisfaction below 100 %), Stopped by the signal, No fuel, No sky, Night, No wind,
Blocked (a rotor's room taken), No water, Full (battery, a drill's container), Flooded / Hit
bedrock / Hit a container (drill), Charging, Discharging, Not connected (a network of one),
Network too big.

## The blocks of v1

All of them are engine blocks (`engine_blocks!`, appended), defined in
`assets/content/rustcraft/electricity.ron`, in the new module `rustcraft:electricity` of
`assets/content/rustcraft/pack.toml` (default enabled; `OFFICIAL_MODULES` grows by one). It
requires `rustcraft:engineering`: the copper coil is made of the signal's copper wire, and the
signal bridge needs the signal. A world's manifest lists its modules and a module it does not
list is off (`ActiveFeatures::from_manifest`), so a module added later reaches only new worlds
(as the disasters did) unless a manifest migration turns it on (D12). The numbers below are the
starting tuning, in the content file. They were retuned on 2026-12-11 after the vision
artifact's sandbox showed the first ones starving a base: one generator now runs two induction
furnaces, six solar panels one at noon, and a battery a furnace through most of a night.

Look: the concept art of the vision artifact designed every block in 16-px pixel art; its tiles
(`scratchpad/concept/renders/parts/` of the study session, copied into the branch as the
starting point of `generate_power_blocks.py`) are the reference.

### Carrying

- **Power cable** (`power_cable`): a 4/16 thick insulated cable that reaches out to the
  electrical blocks around it on six faces, as the copper wire to its links
  (`client/src/world/rendering/voxel.rs`, `arms`). No collision, a thin outline. A `LIVE` bit
  while its network moved energy in the last seconds (on at once when energy moves, off after 2 s
  without flow but never sooner than 5 s after it last went on or off): a cyan line pulses along
  it (an animated texture, glowing).
- **Power pole** (`power_pole`): a thin post with a crossarm and two insulators, a conductor. A
  **wire spool** (`wire_spool` item) used on a pole then on another strings an overhead line
  between them, within `LINE_REACH` (32) blocks and in sight (the zipline's test), at most four
  per pole; a line used with the spool again, or a pole broken, takes its lines down and drops
  their spools. Lines conduct as a face would.
- **Breaker** (`breaker`): a box on the line, a conductor while closed. A right click opens or
  closes it by hand (`MANUAL_OPEN` bit); a signal received opens it (`OPEN` shown). The network
  is cut in two while it is open.

### Producing

| Block | Rated | Rule |
|---|---|---|
| **Combustion generator** (`combustion_generator`, lit `lit_combustion_generator`) | 1.5 kW | Burns any furnace fuel (its `Furnace::fuel` slot, filled by hand or by a funnel from a side). A fuel holds 20 J per tick it would burn in a furnace (`FUEL_JOULES_PER_TICK`): a coal 32 kJ, about 21 s at full load; it burns only for the energy used, so a coal smelts as many items in an induction furnace as in a furnace (8), only faster. Lit while burning; smoke. |
| **Solar panel** (`solar_panel`, a slab) | 150 W | Times the daylight of the signal's sensor (`daylight`, 0 at night, 15 at noon) over 15, times the weather (rain 0.5, thunder 0.25), only under open sky (`sees_sky`, cached and refreshed every 5 s). |
| **Wind turbine** (`wind_turbine`, the nacelle; its rotor is drawn) | 1.2 kW | Times the height (0 at sea level, full 64 blocks above it), times the weather (clear 0.6, rain 0.9, thunder 1.2), times a slow gust of ±20 % (a pure function of the world tick and the position). Its rotor, 3 blocks in radius, faces its direction and needs its disk free of blocks and of another rotor (checked every 2 s): Blocked otherwise. |
| **Water wheel** (`water_wheel`, the axle; its wheel is drawn) | 80 W a point, 1.28 kW at most | Its wheel, 3 blocks across, stands in the plane across its axle; each of the 8 cells around the axle holding flowing water (level 1–7) scores 1, falling water (level 8) 2. The Abyss's falls are real falling water. |
| **Lightning rod** (`lightning_rod`) | 500 kJ a strike | A strike drawn within `ROD_REACH` (64) blocks of a rod that sees the sky lands on the nearest such rod instead (`LightningStrike` at its tip, as today): no fire, no damage there. Its energy goes into the batteries of its network. Glows hot 5 s (`hot_lightning_rod`). |

### Storing

- **Battery** (`battery`): 400 kJ, takes and gives up to 2 kW. Its front shows 0 to 4 bars
  (`level` bits, with hysteresis). Broken, it loses its charge (charged items are later). A
  gauge behind which a battery stands reads its fullness 0–15: `signal::fullness` reads only
  containers today and is extended to ask the power module for a battery's cell; the power sim
  wakes the gauges beside a battery whose fullness changed.

### Using

- **Induction furnace** (`induction_furnace`, lit `lit_induction_furnace`): a furnace with no
  fuel: 800 W, smelts in 100 ticks at full power (a furnace 200), 4 kJ an item, slower when starved. Same
  dialog with the fuel slot replaced by a power gauge, same funnel rules for input and output.
- **Drill** (`drill`): digs the 3×3 column below it, a layer at a time from the top, down to
  the bottom of the world, at 2 kW; a block costs 1 kJ plus 1.5 kJ per point of hardness. Drops
  go into the container above it, or else beside it (north, east, south, west), or else on top
  of it. As it goes down it lays **drill pipe** (`drill_pipe`, no item, drops nothing) in the
  centre column; broken, the drill takes its pipe away. It stops (with a status) at an
  unbreakable block, a liquid, a block that holds something (a chest, a furnace...), a mod's
  blast shield (`Tnts::shields`), or a full container.
- **Tesla coil** (`tesla_coil`): charges a 2 kJ buffer at up to 2 kW; once a second, if
  charged, strikes the nearest hostile mob (`MobKind::is_hostile`) within 8 blocks in sight of
  its top for 6 damage and a small push, spending the buffer. Never players, villagers, tame
  animals. An arc is drawn (`PowerArc`) and heard.

### Tools and parts

- **Multimeter** (`multimeter`, an item): held and aimed at an electrical block within reach, a
  card shows the device (kind, status, its rate, its charge) and its network (made, asked,
  delivered, stored and capacity, satisfaction, devices by role), with a 30-second history
  drawn by the client from the readings it got. The client asks every 10 ticks while aiming
  (`PowerProbe`), the server answers (`PowerReading`).
- **Copper coil** (`copper_coil`): the part of most recipes (eight copper wires around an iron
  ingot).
- **Wire spool** (`wire_spool`): an overhead line.

Recipes use existing materials: copper ingots and the signal's copper wire, iron, glass,
crystal shards, planks, wool, the furnace, an iron pickaxe and a diamond for the drill.

## Server (`server/src/world/power/`)

- `PowerModule` and a `FeatureSet::Power` (`server/src/network/dispatcher.rs`,
  `server/src/modules/mod.rs`), the system in the BlockChanges chain after `logistics_system`
  (so funnels feed generators first) and before `tnt_system`: rebuild, balance, effects.
- Effects applied by the system: furnace outputs (induction), blocks dug and their drops into
  containers (`BrokenBlock` and `drop_block_items`, as the harvester), pipe laid, zaps
  (`spells::bodies::hurt_mob`-like path), lit/unlit swaps, `level` stage changes, `PowerArc` to
  players within 64 blocks, `ModSound` for one-shots.
- `tick_furnaces` skips the generator and the induction furnace (the power system ticks them).
- Weather hook: after `draw_strike`, the nearest rod within `ROD_REACH` that sees the sky takes
  the strike; the sim gets `strike(rod)`.
- Probe handler: `PowerProbe { at }` from a player within reach answers `PowerReading` from the
  sim's averages.
- Lines: stringing and cutting simulated in `shared/src/players/blocks.rs` (both sides, as
  ziplines), the server saves them in `WorldMeta` (a `#[serde(default)]` field, `world.ron`) and
  sends `PowerLines` to every client on change and at join.

## Network

| Message | Way | When |
|---|---|---|
| `PowerProbe { at }` | client → server | every 10 ticks while a multimeter aims at a power block |
| `PowerReading { at, device, net }` | server → client | the answer |
| `PowerLines { lines }` | server → client | at join and when lines change (all of them, as `Ziplines`) |
| `PowerArc { from, to }` | server → client | a Tesla strike, to players within 64 blocks |

All in the `Feature` envelope (feature `power`, version 1). One file
`crates/protocol/changes/electricity.md`.

## Client (`client/src/world/power/`)

- Looks: `of_power` in `voxel.rs` (cable arms, pole, breaker states, battery bars), `BlockLooks`
  states in `meshing.rs`, textures from `tools/assetgen/generate_power_blocks.py` (manifest
  target `power_blocks`), the cable's live texture animated (`.anim.ron`) and glowing
  (`GLOW_BIT`).
- Rotors: entities for the wind turbines and water wheels within 96 blocks, turning at
  `wind_factor` / `water_score` (D7), blurred blades at speed.
- Lines: catenary meshes as the ziplines' cables.
- Arcs: a jagged violet-white bolt for 0.25 s per `PowerArc`, a crackle.
- Multimeter card: a HUD card (the F3 cards' style) while holding the multimeter, with the
  sparkline; nothing while the inventory is open.
- Particles: generator smoke while lit, drill dust and sparks at the head (the lowest pipe),
  sparks at a struck rod.
- Sounds (`tools/assetgen/generate_feature_sounds.py`, `power/`): hum of working machines
  (loudest within 16 blocks), turbine swish by speed, zap, breaker clack, strike captured.
- Codex guide `assets/codex/guides/electricity.{en,fr}.md`; `assets/lang/{en,fr}.ron` keys for
  items, statuses and the card.

## Saving

- Device state: `<world>/power/x_y_z.bin`, `Vec<(local IVec3, PowerCell)>`, bincode + lz4, as
  the furnaces (`container_files.rs`), threaded through `ChunkContents`.
- Lines: `WorldMeta::power_lines` in `world.ron`.
- Networks: never saved; rebuilt at load, deterministically.

## Testing

Unit (shared, `power/net.rs`): conservation (produced = consumed + charged + lost, to the
millijoule) over random networks; equal satisfaction; renewables before fuel; batteries share in
proportion to what each can take or give; a breaker splits; flood respects the budget and
resumes.

Server (`server/tests/it.rs`, a `power.rs` file): a generator with coal charges a battery; a
starved furnace smelts slower than a fed one; the signal stops a generator; a gauge reads a
battery; a drill digs into a chest and stops at a liquid; a Tesla coil hurts a zombie and not a
player; a rod takes a strike and charges its battery; a line joins two networks and its pole's
break splits them; device state and lines survive a save and a load; a chunk unloaded removes
its devices from the network.

Client: one e2e smoke test (place a generator, a cable, a battery; aim the multimeter; the card
shows). No golden, no pixel test.

## Vision (beyond v1)

The artifact tells it in full; the engine sockets it needs:

- **Wave 2, Le Réseau**: charged items (an `ItemStack` charge) and a charger; electric tools
  (drill, chainsaw), electric lamps and floodlights, elevators, powered rails on electricity,
  steel pylons with longer spans, transformers as range boosters, a substation block that shows
  a whole grid.
- **Wave 3, L'Industrie**: machines that turn matter: crusher (ore doubling), electrolyser
  (water into hydrogen and oxygen), assembler (crafting by itself), pumps, refrigeration.
- **Wave 4, Vers les étoiles**: on-board networks of vehicles (lot 7) then ships; solar in the
  Void (no night, no weather, ×2), air generators from the electrolyser's oxygen, ion thrusters,
  docking connectors that share power between grids, an RTG for the dark side of a moon.
- **Wave 5, Merveilles**: a Tesla tower powering devices without wires within a radius, a
  storm farm, an ether reactor (magic meets technology), the Ember Heart as a reactor, an orbital
  solar station beaming power to a ground dish.
- **Mods**: a WIT `power` interface (the network at a position, draw and feed energy for a
  mod's own block declared with a `power:` field), so packs add machines without Rust.

## Lots

1. **Foundation**: every block and item of v1 declared at once (ids, content, lang names,
   textures, looks), the `power` module (kinds, specs, cells and their saving, `PowerSim` with
   rebuild and balance, unit tests), the server system and module, cables, battery, combustion
   generator, induction furnace (dialog), the signal bridge (stop, gauge). Playable: burn coal,
   charge a battery, smelt.
2. **Multimeter**: probe and reading, the HUD card with its history; statuses; the Codex guide.
3. **Renewables**: solar panel, wind turbine and its rotor, water wheel and its wheel, lightning
   rod and the weather hook.
4. **Machines**: drill with its pipe and effects, Tesla coil with its arcs.
5. **Distance and control**: poles, wire spool, overhead lines (save, messages, drawing),
   breaker.
6. **Feel and finish**: sounds, particles, glow, Codex complete (en, fr), changelog fragment,
   architecture page (`docs/reference/architecture/gameplay-world.md`), `docs/FEATURES.md` row,
   e2e smoke test, tuning, play build.
7. **On-board power**: built, widened, in `docs/rfcs/electricity-aboard.md` (networks aboard,
   electric motor, ion thruster, solar in the Void, ship plug and shore socket, air regenerator,
   the rule `drilling`).
8. **(If time) The mods' API**: `power` interface.

## Left to the builder

Textures and models (16-px pixel art, the concept art's look: cyan for electricity, never the
signal's copper red), the card's layout, sound design, the exact hysteresis numbers, the data
layout inside `PowerSim`, and the tuning of every number above against play.
