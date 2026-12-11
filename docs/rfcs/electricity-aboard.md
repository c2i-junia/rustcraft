# Electricity aboard

Status: built, 2026-12-11, on `feat/electricity-aboard`: lots 7a–7d, with the deviations of
"As built" below. Lot 7 of `docs/rfcs/electricity.md`, widened. Ordered by the owner on 2026-12-11 ("go go go, fais tout ça") after this proposal:
power aboard vehicles, an electric motor, solar power in the Void, a shore plug, then an ion
thruster and an electric air regenerator. The owner left the three open points of wave 1 to the
designer (calls C1–C3 below).

## Why

Electricity was built as the foundation of space (`docs/rfcs/electricity.md`, Why). Since
2026-12-11 the game has rockets, a cockpit, airlocks and the Sparrow (`docs/rfcs/space-living.md`),
and they run on fuel, ergol and the signal only. A vehicle's blocks are a `ChunkMap` of their own
(`shared/src/vehicles/mod.rs`) and the power sim is generic over a `ChunkMap` (D2 of wave 1): the
cost of running it aboard is low, and it turns electricity from a base system into the energy of
ships.

## Goals

- A vehicle's electrical blocks form networks of their own that run in flight: cables, breakers,
  batteries, solar panels, generators, and the new parts. The multimeter reads them.
- A vehicle moves on electricity: an **electric motor** (drives propellers and wheels as an engine
  does) and an **ion thruster** (a weak thrust that needs no air and no ergol).
- Space is where the sun is strongest: a panel in the Void gives twice its noon power, day and
  night, in any weather.
- A ship charges at its base: a **ship plug** aboard resting against a **shore socket** on the
  ground carries the base's power into the ship.
- Bases in space breathe on electricity: an **air regenerator** adds air to its room from power
  alone.
- Readable as in wave 1: every device that does not run says why; the rider sees the charge aboard.

## Non-goals

- Rooms and air on vehicle grids (the cockpit keeps its own breathing): the regenerator works in
  the world's rooms only (stations, moon bases).
- Wind turbines, water wheels, lightning rods, drills, Tesla coils, induction furnaces and overhead
  lines aboard: they say so (`NotOnVehicles`) and do nothing. Each needs the world around a moving
  grid (rotors drawn in world space, strikes, digging, mobs, a furnace dialog on a grid).
- A network across a vehicle and the world, or across two vehicles: they never merge. The plug is
  a transfer, one way, shore to ship. Ship to ship and ship to shore come later.
- A signal aboard: unchanged (the signal does not run on grids today).

## Anti-goals

- A physics body rebuilt because a battery's bars changed: a look change aboard never bumps the
  vehicle's revision.
- Energy made or lost across a plug: what the shore delivers is what the ship receives.
- A ship that loses its charge when saved, loaded or split.

## Decisions

| | Decision | Why |
|---|---|---|
| A1 | One `PowerSim` per vehicle, held by the server's `Power` resource (`vehicles: HashMap<VehicleId, PowerSim>`), stepped right after the world's in the same world tick (`FeatureSet::Vehicles` and the electricity module on). Dropped with its vehicle; a piece split off starts a fresh sim. Never saved: rebuilt from the blocks, as the world's. A vehicle wholly over chunks not loaded stands still, as the world's networks there do; one with an end in the chunks loaded runs whole, its panels over chunks not loaded seeing no sky. | The sim is generic (wave 1, D2). Vehicle grids never unload, so `check_unloaded` is a no-op there. |
| A2 | A vehicle's `PowerCell`s are saved with it (`SavedVehicle`, `VERSION` + 1, older saves load with empty cells) and carried by `split_off` to the piece that keeps their block. | Anti-goal: a ship never loses its charge. |
| A3 | A power look change aboard (`level` bits, lit and hot ids) is sent to the clients as a changed cell **without** `Vehicle::rebuild` (no revision bump, no new body). Lit and hot variants inherit their block's density (`like:`), so the mass is unchanged. | Anti-goal: a battery's bars do not rebuild physics. |
| A4 | Aboard, producers read the world at the vehicle's pose: daylight and weather are the world's; a panel sees the sky when its grid cells above (grid +Y) are free **and** the world column above its world position is open; its sunlight is also multiplied by `max(0, up · Y)` where `up` is the grid's +Y in the world (an upside-down ship's panels give nothing). | Aboard, `grid.air_at()` is always 1 and the grid has no sky: the world must be read through `pose.to_world`. |
| A5 | **Solar in the Void**: a panel whose world y is at or above the vault's `void_bottom` (where `ChunkMap::air_at` is 0) gives `VOID_SUN_FACTOR` = 2 times its rated power's noon share, whatever the daylight and the weather. Ground panels too (bases above the vault). | The space study's promise ("no night, no weather, ×2") and the reason to build solar ships. |
| A6 | A **combustion generator aboard burns the vehicle's tank** (`Vehicle::fuel`, the engines' fuel), not a furnace slot: the furnace dialog cannot address a grid. A fuel poured on a generator aboard goes into the tank (`fuel::is_burner` grows). `E` joules burn `E / FUEL_JOULES_PER_TICK` units of the tank (the tank counts furnace ticks). Creative's `free_fuel` makes it free. | Uses the tank players already fill; one fuel gauge aboard. |
| A7 | The multimeter reads blocks aboard: `PowerMsg::Probe` and `PowerReading` carry `vehicle: Option<VehicleId>`; the client aims at grids as building aboard does (the deck frame of `building::aims_at_grid`), the nearest hit wins. | Anti-goal of wave 1: a device that does not run says why. |
| A8 | The rider's HUD shows the charge aboard: `VehicleMotion` gains `charge: Option<u8>` (the batteries' fullness aboard, 0–100, none without a battery) and `powered: bool` (the motors and ion thrusters got at least half of what they asked on the last world tick). | A pilot must know when the battery runs out before the motor stops. |
| A9 | The **electric motor** (`electric_motor`) is a vehicle part (`PartKind::Motor`) and a power consumer (rated 1 kW). It adds an engine's power (`ENGINE_POWER`) to the drive, times its satisfaction (0–1) of the last world tick. The motors are asked together the part of the drive the fuel engines leave, in motors at full power (the most of the last physics steps; 0 when idle); the networks aboard serve it in their order, the running motors of each sharing what those before left, so that a motor a lever holds, or one on a network that cannot feed it, leaves its part to the others. A drive no motor could serve counts as asked for A8. It never burns fuel. Fuel engines and motors pool their power: fuel engines first, motors for the rest. | Same feel as an engine, silent, free when the sun shines. |
| A10 | The **ion thruster** (`ion_thruster`) faces six ways as a thruster (`PartKind::IonThruster`, a power consumer rated 3 kW): `throttle × ION_THRUST × satisfaction`, `ION_THRUST` = `THRUSTER_THRUST / 3`, **no air factor**, no fuel, no ergol. It asks its rated power times its throttle. | Cruising in the Void without ergol; the nozzle keeps the take-off. |
| A11 | The **ship plug** (`ship_plug`, aboard, a producer) and the **shore socket** (`shore_socket`, in the world, a consumer) face a way (as a thruster's front). They are **plugged** while the vehicle rests (anchored, or slower than `PLUG_REST_SPEED` = 0.5 block/s) and the world cell in front of the plug (its centre + facing × 0.6 through the pose, as the landing gear feels) holds a socket. Rate 4 kW. The plug holds a buffer of 8 kJ in its cell: the socket asks `min(rate, buffer room)`, what it is delivered fills the buffer; the plug offers `min(rate, buffer)` and spends only what its network used (as a generator burns). | Two separate sims, one exact transfer; the ship's batteries charge from the plug's offer like from any producer. |
| A12 | The **air regenerator** (`air_regenerator`, a consumer rated 1 kW) adds `REGEN_AIR_PER_TICK` = `AIR_PER_TICK / 2` to the room it stands in, times its satisfaction (fractions carried in its cell). It asks nothing when the room is full (`Full`) or not sealed (`NotSealed`). Aboard: `NotOnVehicles`. | A base that breathes without ice; slower than the ice generator, so ice stays useful. |
| A13 | New statuses: `NotOnVehicles` (a world-only device aboard), `OnlyOnVehicles` (a plug in the world), `Unplugged` (a plug or socket with no partner), `NotSealed` (a regenerator), `ForbiddenByRule` (a drill, C3). Each named in en and fr and explained in the Codex. | Wave 1's rule. |
| A14 | All new blocks are engine blocks of `assets/content/rustcraft/electricity.ron` (module `rustcraft:electricity`), but the regenerator, which goes beside the air generator if the content checker needs it there. A world with space living and no electricity, or the reverse, loads and plays. | One module for electricity; vehicles are in core. |
| A15 | New messages and fields: one file in `crates/protocol/changes/` per lot that changes them (probe/reading vehicle, motion charge, the rule). | The protocol rule; `keep_inventory` taught that a new `WorldRules` field is a protocol change. |

### Calls on wave 1's open points

| | Call | Why |
|---|---|---|
| C1 | **D12 stays**: existing worlds with engineering keep electricity on. | It shipped and may already be in players' worlds; turning it off would remove blocks they built. |
| C2 | **Tuning unchanged** in wave 1's numbers; the new numbers above are a start, tuned in play in lot 7d. | Nothing played wrong yet. |
| C3 | A world rule **`drilling`** (on by default): off, a drill asks nothing and says `ForbiddenByRule`; `/gamerule drilling false`, and the mods' rules API, set it. | An operator can forbid the digging machine on a server, as `blast_breaking` forbids blasts. |

## Ticks

1. 60 Hz, `vehicle_physics_system`: motors and ion thrusters push with the satisfaction the power
   pass left on the vehicle (non-saved `Vehicle` field), and record the throttle they were asked.
2. 20 Hz, `power_system` (world): rebuild and step the world sim. Plug links are found first
   (A11): each linked socket asks for its plug's buffer room; after the step, what each socket was
   delivered goes into its plug's cell.
3. Right after, the vehicles' pass: for each vehicle, drain its grid's power logs, rebuild, step
   with the vehicle's context (daylight, weather, void, `up`, the throttles asked, the tank), then
   write back the motors' and thrusters' satisfaction, burn the tank for the generators, send the
   look changes (A3).
4. `rooms_system` (after block changes): each regenerator turns what it was delivered into air
   and records whether its room takes air (read by the next tick's want).

## Lots

- **7a. The network aboard**: A1–A8, `NotOnVehicles`, the void (A5) for every panel. Tests: a
  panel aboard charges a battery aboard; a vehicle's network never joins the world's even when
  their cables touch; a look change aboard leaves the revision as it was; a battery's charge
  aboard is saved, loaded back and kept by a split; a turbine aboard says `NotOnVehicles`; a panel
  in the Void gives twice its noon power at night in a storm; an upside-down ship's panel gives
  nothing; a generator aboard burns the tank and stops when it is empty; the multimeter reads a
  battery aboard; the charge aboard reaches the motion message.
- **7b. Propulsion**: A9, A10 (blocks, textures, recipes, parts, forces, client jets and hum,
  HUD). Tests: a motor drives a car with a charged battery and not with an empty one; a starved
  motor pushes less than a fed one; an idle motor draws nothing; a motor never burns fuel; an ion
  thruster pushes in the Void with no ergol and no air; an unpowered ion thruster pushes nothing.
- **7c. Shore and air**: A11, A12, C3. Tests: a plugged ship's battery charges from the shore; a
  moving ship is not plugged; a plug whose cell faces no socket moves nothing; a full ship draws
  nothing from the shore; the shore's delivered energy equals the ship's received energy plus the
  buffer's change; a regenerator fills a sealed room; it draws nothing in a full room or an
  unsealed one and says why; with `drilling` off a drill digs nothing and says so; the rule is
  set by `/gamerule`.
- **7d. Feel and finish**: sounds (motor whine, ion hum, plug click, regenerator hiss), the ion
  jet's cyan glow, the Codex (the electricity guide gets "Aboard"; the living-in-space guide gets
  the regenerator), the changelog fragment, the architecture page and `docs/FEATURES.md`, an e2e
  smoke test, in-game pictures, tuning in play, this RFC as built.

## Left to the builder

Textures (16-px, the wave's cyan for electricity), recipes from existing materials (copper coil,
iron, the engine and thruster they echo), the data layout of the satisfaction and throttles on
`Vehicle`, the sound design, where exactly the vehicles' pass lives (`server/src/world/power/` or
`server/src/vehicles/`), and the tuning of every number above against play.

## As built

What play and review changed from the decisions above (the commits of `feat/electricity-aboard`
tell why):

- **Motors (A9).** A motor's satisfaction is its own share, what it got over its rated power, not
  its network's. The motors are asked together the drive the fuel engines leave, as one drive
  that the networks aboard serve in their order, the running motors of each sharing what those
  before left; a drive no motor could serve counts as asked, so a car whose only motor a lever
  holds is not told it is powered.
- **Propellers and the brake.** A propeller with any grip asks its whole demand of the engines
  and motors, as before; only one with no grip at all (the Void) asks nothing, so that neither
  fuel nor power is spent there. Held by the handbrake, the wheels ask no drive. The client draws
  the propellers turning on power only when the vehicle has a motor, not on its ion thrusters'
  power alone.
- **Chunks not loaded (A1, A4).** A vehicle with any chunk of its box loaded runs whole; one
  wholly over chunks not loaded stands still. A panel whose own chunk of the world is not loaded
  sees no sky, so a ship far away under a roof charges nothing.
- **Generator aboard (A6).** Lit by the cables' rule (at once, out after a while, never sooner
  than a hold), not at each tick it burns, so that it does not blink.
- **The rider's charge (A8).** `charge` and `powered` are on `VehicleView` too, for a vehicle
  seen at rest. The charge of every vehicle with a battery or a motor is told again once a
  second, a change being sent on an unreliable channel, each vehicle at the world tick of the
  second its id falls on, so that they are spread over the second instead of one burst too big
  for a message.
- **The shore (A11).** The socket faces the player who places it, the plug away from the block it
  is placed against. Aboard, the plug's energy is used after the free producers and before the
  generators burn the tank. A plug once linked unplugs only above twice `PLUG_REST_SPEED`, and an
  unplugged plug still gives what is left in its buffer. Both show `state::LIVE` by the cables'
  rule, and click as their energy starts or stops flowing; the click is heard from the socket
  only, the grid's block changes not reaching the client's block sounds.
- **The regenerator (A12).** It breathes into the room its vent faces (`rooms::generator_cell`,
  its front first, else a side), not the room it stands in. It keeps its room's air in its cell
  with the vent cell it breathed it through, and a room found anew takes that air only through
  the same cell; a room cut by a chunk not loaded is kept as not known, its air kept, and filled
  again once that chunk loads. It shows that it works (`state::WORKING`) by the cables' rule, and
  is heard. The rooms keep the regenerators they know instead of scanning every power cell each
  tick, looking through them once a second for those whose chunk loaded.
- **The wire spool aboard.** It strings no line on a grid: a press on a pole aboard is spent, a
  press on any other block aboard does what an empty hand does (a breaker turns).
- **Numbers (C2).** The numbers above stand as designed: no tuning in play was done. The
  in-game pictures of lot 7d are taken separately; the smoke end-to-end test is the rider's
  charge line (`client/src/e2e/vehicles.rs`).
