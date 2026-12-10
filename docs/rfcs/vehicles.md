# Vehicles

Status: the playable proof of concept on `feat/vehicles`, lots 0 to 8 done and lot 9 in part,
2026-12-10; not merged. Ordered by the owner on 2026-12-09: a study (the vision artifact
"Larguer les amarres") and a playable proof of concept, ideally ready to merge.

Player-built vehicles: boats, wheeled vehicles and aircraft, built block by block and moved by a
physics engine. Far inspirations: Scrap Mechanic and Space Engineers. Close prior art in
block games: Valkyrien Skies and Create's contraptions (Minecraft mods).

## Why

The owner's words: vehicles are there "to travel in a fun way". So the measure of success is
the feel of a ride, not the realism of the physics. Physics serves two things: a vehicle
behaves as it is built (a wooden hull floats, an iron one sinks, a plane needs wings with an
angle), so building is a game; and the world reacts (waves of the terrain under the wheels,
crashes that tear blocks off).

## Goals

- One mechanism for every family. A vehicle is a grid of ordinary blocks; a few blocks are
  parts (engine, propeller, wheel, wing, flap, balloon, thruster, gyroscope, helm) that put
  forces on the grid. A boat, a buggy, a plane and an airship differ only by their parts.
- Free rotation (six degrees of freedom): a vehicle heels, capsizes, flips, banks, dives.
- Build on the vehicle itself, at rest or moving, like on the ground.
- Multiplayer from the start: the server simulates; players walk on a moving deck, ride as
  passengers, see each other aboard without jitter.
- A crash tears blocks off; a vehicle cut in two becomes two vehicles.
- Survival: parts are crafted; engines burn fuel.

## Non-goals (v1)

- Weapons, cannons. Joints between grids (hinges, bearings, pistons, connectors): later.
- Mobs and dropped items riding a vehicle: they are not carried in v1 (they stay in the world
  frame; an item dropped on a deck falls through it).
- The mod API for vehicles: later (sketched below).
- Client-side prediction of the vehicle's physics: the driver's vehicle is extrapolated, not
  simulated, on the client in v1.

## Anti-goals

- A vehicle that is a chore to fly. Every family must be drivable with the same seven keys,
  and an airship must hover by itself.
- Jitter. A player standing on a moving deck must not be corrected every frame.
- A server that stalls: the physics of a world is bounded (blocks per vehicle, vehicles per
  world, terrain colliders built only near awake vehicles).

## Decisions

| | Decision | Why |
|---|---|---|
| D1 | Rapier (`rapier3d` 0.36, no `bevy_rapier`), on the server only in v1 | Contacts, CCD, joints for later, and a native voxel collider (`Voxels`, voxel-voxel contacts in parry 0.31). Only the server simulates vehicles, so the client does not build it; moving it to `shared` stays possible when the client predicts. |
| D2 | A vehicle's blocks are a `ChunkMap` of their own, in grid coordinates | The movement, collision, raycast and meshing code all take a `ChunkMap`: they run unchanged on a grid. |
| D3 | A player aboard is simulated in the grid's frame | The deck does not move in its own frame, so walking aboard predicts exactly, whatever the vehicle does. |
| D4 | Gravity comes from `gravity_at(pos) -> Vec3`, Rapier's gravity is zero | The space study (another session) needs zero-g, 6 directions and per-body strength. |
| D5 | Per-part forces, computed each physics step from the grid's parts | One model for every family; adding a part is adding a force. |
| D6 | Mass, centre of mass and inertia from the blocks (density per block), not from the collider | Wool floats, iron sinks; the build overlay shows the same numbers the server uses. |
| D7 | The first block of a vehicle is the Core (`vehicle_core`); a vehicle is anchored until its Core is used | Build an airship in the air or a boat on water without it moving; free it when ready. |
| D8 | One control scheme: forward/back, left/right, rise (jump), sink (sprint), leave (sneak) | Each part reads the channels it understands (below). |
| D9 | Poses at 20 Hz (world ticks), Hermite-interpolated with their velocities | Smooth at a fraction of 60 Hz bandwidth; the aboard frame hides the interpolation delay. |
| D10 | Vehicle physics runs every real-time tick (60 Hz) | The physics step of a typical world costs tens of microseconds (spike below). |

## The spike (2026-12-09)

`rapier3d` 0.36 in a scratch project, release, one core:

- a 9×2×5 raft (63 blocks, `Voxels` collider) dropped on a `Voxels` terrain rests at 0.0002
  block of penetration; 600 steps take 7–12 ms (about 15 µs a step);
- per-block buoyancy floats a wooden raft exactly at its expected waterline (60 % for a flat
  raft of density 0.6, 84 % with its walls), stable after 2 s with a linear water drag;
- 20 vehicles of 400 blocks on terrain: 600 steps in 270–340 ms (about 0.5 ms a step).

Pitfall: `RigidBody::reset_forces` clears only the force; the torque of `add_force_at_point`
keeps accumulating unless `reset_torques` is called too (it blew the raft up).

## The model

### Data (`shared/src/vehicles/`)

```rust
pub struct VehicleId(pub u64);              // given by the server, saved

pub struct Vehicle {
    pub grid: ChunkMap,                     // blocks in grid coordinates (D2)
    pub pose: VehiclePose,                  // position of the grid's origin + rotation
    pub velocity: Vec3, pub spin: Vec3,     // linear and angular, world frame
    pub anchored: bool,
    pub controls: Controls,                 // the driver's channels, for the visuals
    pub mass: MassReport,                   // mass, centre of mass (grid frame), inertia
}

pub struct VehiclePose { pub translation: Vec3, pub rotation: Quat }
```

`ChunkMap::vehicles: Vehicles` holds them on both sides, as it holds the portals and the
ziplines, so the shared simulation reads them from the world it already receives.

A grid lives inside `[-64, 64)³` around its Core and holds at most `MAX_VEHICLE_BLOCKS` (4096)
blocks. A world holds at most `MAX_VEHICLES` (256).

### Density and mass (D6)

Each block has a density (water = 1). Content gets an optional `density` field; without it, the
density comes from the block's tools: axe 0.6 (wood), pickaxe 2.4 (stone), shovel 1.6, shears or
none 0.3 (wool, leaves), glass 2.5, metal blocks 7.8. `mass_report(grid)` sums unit cubes:
mass, centre of mass, inertia tensor (parallel axes). The server gives it to Rapier as
additional mass properties (colliders have density 0); the client computes the same for the
build overlay.

### Physics (server, `server/src/vehicles/physics.rs`)

`VehicleWorld` (a resource, one per server world, i.e. per `ChunkMap`) holds a Rapier
`PhysicsWorld` with gravity zero (D4), a body per vehicle (fixed when anchored, dynamic otherwise,
CCD on) with a `Voxels` collider of its colliding blocks (parts that must not scrape, wheels and
propellers, are left out), and fixed terrain bodies: one `Voxels` collider per world chunk that an
awake vehicle's box (inflated by its speed over 0.25 s plus 2 blocks) overlaps. Terrain colliders
are rebuilt when a block of their chunk changes and dropped 10 s after no vehicle needs them.

A vehicle over unloaded chunks freezes (its body sleeps, kinematic), as mobs do. Under the world's
floor no chunk ever loads, so a vehicle there waits for none: it falls on, and once its box is
wholly under `void_y` (64 blocks below the floor, where dropped items are lost) it is removed.

Each real-time tick, before `step`:

1. **Gravity**: `m · gravity_at(centre of mass)` at the centre of mass.
2. **Buoyancy and water drag**, per block: the block's centre in the world, the liquid height
   of its cell (`liquid_height`) gives the submerged fraction `s`; force `s · ρ_liquid · |g|`
   against gravity at the centre, and a drag `-c · s · v_point`. Sealed air counts: an empty
   grid cell enclosed by the grid on its four sides and below ("bowl test", recomputed when the
   grid changes) displaces water as a block of density 0, so an iron hull with a hold floats.
3. **Air drag**, per exposed face, small.
4. **Parts** (below).

Then `step`; then the poses and velocities are copied into `ChunkMap::vehicles`, and the contact
force events go to the damage system.

### Parts and channels (D5, D8)

The helm's facing defines the vehicle's frame: forward, right, up (grid axes). Channels:
`forward` (W/S, -1..1), `turn` (A/D), `rise` (jump/sprint, -1..1). Parts read them:

| Part | Block | Force |
|---|---|---|
| Helm | `vehicle_helm` | A seat: the player sitting on it drives. Its facing is forward. |
| Engine | `vehicle_engine` | Power for propellers, wheels and thrusters, shared among them; burns fuel in survival. |
| Propeller | `vehicle_propeller` | Thrust along its axis, either way (astern at 40 % of its push): an axis along forward reads `forward` (plus `turn` when it sits left or right of the centre of mass: differential thrust); a vertical axis reads `rise`. In water it pushes 4× harder. Needs engine power. |
| Wheel | `vehicle_wheel` | A ray-cast suspension along the grid's down: spring, damper, rest length; tyre forces with friction limited by load. Drive from `forward` with engine power, astern at 40 % of it; wheels ahead of the centre of mass steer with `turn`; `rise` is the handbrake, on a vehicle where no part climbs with it (a plane pulling up on its run-up must not stand on its nose). Not in the collider. A vehicle whose wheels do not carry it rests on its hull, which drags (`Vehicle::hull_on_ground`): its driver's line says so. |
| Wing | `vehicle_wing` | A flat plate: force `-k · (v·n) · |v| · n` along its normal `n`, with `k` from the medium (air, or water when submerged: a keel). Gives lift with an angle of attack, and drag. A level wing lifts as if tilted up by 8° toward the front (a cambered wing): a plane built flat flies once fast enough. |
| Flap | `vehicle_flap` | A wing whose normal turns up to ±20° with a channel chosen by its place: horizontal behind the centre of mass → `rise` (pitch); horizontal far left or right → `turn` (roll); vertical behind → `turn` (yaw, and a rudder in water). |
| Balloon | `vehicle_balloon` | Lift against gravity; holds the vertical speed at zero when `rise` is 0, climbs or sinks with it, within its maximum lift. |
| Thruster | `vehicle_thruster` | Strong one-way thrust out of its nozzle, read from the channel of its direction; burns fuel fast. |
| Gyroscope | `vehicle_gyroscope` | Pure torque: rights the vehicle and damps its spin; `turn` yaws. With the space study: inertial dampeners. |

Parts face six ways: the block's `BlockDirection` plus up/down bits of `level`, as the signal's
rams. A part placed against a block faces away from it (a propeller put on a stern faces back).
A plate (wing, flap) placed against a side stands horizontal; placed against a top or a bottom it
stands vertical, its normal across the placer's look.

### Controls and driving

Sitting on the helm is sitting on a chair aboard (`players::sitting`, in the grid frame), and
makes the player the vehicle's driver. The driver's held keys become the channels; sneak stands
up. The driver's input reaches the server each real-time tick; the server sets the vehicle's
`Controls` and broadcasts them with the pose (the visuals of propellers, flaps and flames follow
them).

Camera: a seated driver gets a chase camera (behind and above the vehicle, orbit with the mouse,
smoothed); first person stays available.

### The aboard frame (D3)

`Player::deck: Option<Deck>` (`shared/src/vehicles/aboard.rs`), part of the `MovementState`:
the vehicle, and the player's position and velocity in its grid. `Player::position` and
`velocity` stay in the world for everything else (the view, the blows, the reach, the others),
found from the deck through the vehicle's pose. While aboard, the movement simulation runs on the
grid's `ChunkMap` in the grid's frame: walking, jumping, sitting, stairs and ladders work
unchanged on a deck. "Down" is the deck's down (sea legs): a tilted deck does not make the player
slide; a deck tilted beyond 70° throws its standing players off, and keeps those seated (the
driver of a plane diving or climbing). The reconciliation compares the deck, not
the world position (`MovementState::approx_eq`).

Each input names the vehicle the client drew its player on, or near enough to board, with its
pose, velocity and spin as drawn (`PlayerFrameInput::deck_frame`, `aboard::frame_for`). Both
sides move the player with that frame, so the look turned into the grid, the boarding and the
velocity kept on leaving are the same on both: the walk aboard is predicted exactly. The server
takes the client's frame within 16 blocks and 0.6 rad of its own pose, its own beyond
(`aboard::checked_frame`). The camera's yaw turns with the vehicle's yaw while aboard, and the
local player is drawn on the deck as the vehicle is drawn.

- **Boarding**: a player in the world whose feet stand on a block of the named grid, or whose
  move crossed one, or whom the deck rose into by no more than 0.6, boards: its velocity minus
  the grid's at that point moves into the grid's frame.
- **Leaving**: a player aboard whose box leaves the grid's box (inflated by 2 blocks), or whose
  world box enters world terrain (a low bridge sweeps it off), or, standing, whose deck tilts
  beyond 70°, leaves, with the grid's velocity at that point added. What holds it to places of the grid (a
  seat, a chain, a cable, a wall it climbs) lets go.
- **Vehicles as obstacles**: a player in the world who walks into the named grid's side stays
  where it was across, as against a wall (`aboard::bump`).

The server carries the players aboard after each step of the physics (`aboard::carry`); the
others see them at those world positions, interpolated as any player, on the same timeline as
the vehicle.

### Building on a vehicle

- The Core item placed in the world creates a vehicle of one block there, anchored, axis-aligned
  on the world grid. A right click on the Core with nothing to place in the hand (empty, a tool,
  a fuel) lifts or drops the anchor (dropping it again aligns nothing: an anchored vehicle stays
  where it is, at any angle); a block in the hand is placed against the Core, as against any. The server tells each change of
  the anchor, by a click or `/vehicle anchor`, to the players within 24 blocks of the Core: a
  line over the hotbar (`hud.vehicle.anchored`, `hud.vehicle.unanchored`) and the sound of the
  chain (`vehicle/anchor_drop`, `vehicle/anchor_lift`). The prefabs keep their Core a block or
  more away from the helm, so that a driver's click does not take one for the other.
- The clicks of an input go to the grid it names (`deck_frame`) when the camera ray, moved into
  the grid's frame, hits the grid nearer than the world (`building::aims_at_grid`). The world's
  code of the blocks then runs on the grid's `ChunkMap`, the player and its look moved into the
  grid's frame (`building::interact_on_grid`): breaking, placing, cracks, chairs and the helm work
  aboard as on the ground, predicted by the client on its copy of the grid. The server tells the
  aimed cell and the one before it again after each such input, so that a refused prediction is
  undone; the vehicle is counted and weighed again (`Vehicle::take_in_edits`).
- Sitting on the helm from the world boards the player, on the seat.
- Breaking a block that disconnects the grid splits it: each part but the largest becomes a new
  vehicle with the same velocity (`split_grid`, a flood fill over face neighbours). A grid without
  its Core keeps going; a new Core is not needed.
- The mass report, the sealed air and the parts list are rebuilt on every change.

### Damage

Rapier's contact force events above a threshold break the vehicle's blocks near the contact whose
strength (from hardness) is below the impulse; the blocks drop as items (survival) or vanish
(creative). The grid may split. A world-frame player in a vehicle's way faster than 6 blocks/s
takes damage and knockback (`DeathCause::RunOver`); slower, it is only pushed aside. Mobs are
not hit in v1.

### Fuel

A vehicle has one tank, `Vehicle::fuel`, counted in ticks of a furnace's burning
(`furnace::fuel_ticks`: a coal 1600, a plank 300), `MAX_FUEL` at most (twenty coals). A right
click on an engine or a thruster with a fuel in the hand pours one in, when it fits (sneak to
place a block against it instead); a lava bucket leaves its bucket. An engine burns at a
furnace's rate for the share of its power in use, a thruster at twice that for its throttle:
an idle or anchored vehicle burns nothing. Dry, engines give no power and thrusters no thrust;
balloons, wings and gyroscopes need none. A vehicle whose driver is in Creative burns nothing
(`Vehicle::free_fuel`, set from the driver each tick, not saved), and `/vehicle spawn` fills the
tank. The driver's HUD shows the tank of a vehicle that burns fuel.

### Network

Server to client:

| Message | Channel | When |
|---|---|---|
| `VehicleSpawned { id, grid, pose, velocity, spin, anchored, fuel, free_fuel }` | gameplay (reliable) | entering view (12 chunks), creation |
| `VehicleBlocks { id, updates }` | gameplay | a block of the grid changed |
| `VehicleMotions { tick, entries }` | snapshot (unreliable) | each world tick, vehicles in view that moved: id, pose (f32 position, rotation as 4×i16), velocity, spin (i16), controls (3×i8), anchored, fuel (u16), free fuel |
| `VehicleRemoved { id }` | gameplay | gone or out of view |
| `VehicleTorn { id, blocks }` | gameplay | an impact tore blocks off: their world centres and ids, to players within the view (the crash's sound and pieces) |

Client to server: `VehicleEdit` (standard, reliable); the driving channels ride in the existing
`PlayerFrameInput` (keys held).

`PROTOCOL_ID` is bumped once for the branch, at merge time.

### Client

- `client/src/vehicles/`: `ClientVehicles` keeps each grid (`ChunkMap`) and a pose track.
- Drawing: each 32³ group of a grid is meshed by the terrain mesher (`chunk_faces_at`,
  `group_mesh`) into the any and cutout buckets only (no side culling: the grid turns), under a
  root entity whose `Transform` is the interpolated pose. Lighting is baked from the grid alone,
  then scaled by the world's light at the vehicle. Sway, biome tint and liquids are stripped from
  vehicle faces.
- Moving parts (propeller blades, wheels, flaps, flames) are child meshes animated from the
  controls and the speed; a wheel's height comes from a client ray cast on the terrain. A wheel is
  a disc on each side of its cell and, between them, the band of its tyre. The helm is drawn
  half high, at its collision box, so that a seated driver's eye is never inside it.
- The driver's own vehicle is drawn at the latest pose extrapolated to the present (no
  interpolation delay), other vehicles interpolated.
- The news of the vehicles is read from the loading screen on: the vehicles in view when the
  player joins (one saved with the world near it) are told while its terrain loads, once.
- HUD while driving: speed, altitude, fuel (out of Creative), and that the hull drags on the
  ground when the vehicle has wheels that do not carry it. Build overlay (`overlay`) while
  holding a part near a vehicle, with gizmos: centre of mass, forward, thrust arrows, wing
  normals, wheels.
- Particles (`effects`): engine smoke and thruster flame with the throttle, spray off the keel's
  cells in water and dust off the wheels on the ground (of the ground's minimap colour) with the
  speed, and the pieces of torn blocks (of their colours).
- Sounds (`audio/vehicles.rs`): engine, propeller and thruster loops of the loudest vehicle at
  work within 48 blocks (pitch and volume with the throttle; the engine idles under its local
  driver), the wind aboard with the speed, a crash at each `VehicleTorn`, and the anchor's chain.
  The engine, propeller, crash and anchor are generated (`tools/assetgen/generate_feature_sounds.py`, `vehicle/`); the
  thruster is the Rocket Boots' roar.

### Saving

`<world>/vehicles.bin` (`server/src/vehicles/save.rs`), every vehicle of the world in one
file: its id, the grid's chunks (block ids in the numbers of the world, `SavedBlocks`, as
chunks), the pose, the velocities and the anchor. Written whole at each save of the world,
before its metadata (which lists the numbers of the blocks); read at load. A world that never
had a vehicle writes nothing. Ids are random and checked against the vehicles already there.

### Commands and blueprints

`/vehicle spawn <blueprint>` (operator) puts a prefab in front of the player, wherever it looks
(up or down too), and refuses one whose box would come within a block of another vehicle's box
(born in it, both would be thrown apart and torn); `/vehicle save
<name>` saves the vehicle aimed at or ridden; `/vehicle remove`; `/vehicle list`. Blueprints are
RON with a palette of block names (as `SavedMap`), in `assets/vehicles/` (prefabs: raft, motorboat,
buggy, biplane, airship) and `<game folder>/blueprints/`.

### Later: mods

A WIT `interface vehicles` (spawn from blueprint, pose, local get/set block, seats, apply force)
beside `mobs`, after v1.

## Lots

0. Foundation: data, Rapier world, terrain colliders, gravity, buoyancy, network, client drawing,
   `/vehicle spawn`, saving. A raft falls and floats.
1. The aboard frame: walk on a moving deck; vehicles as obstacles; others drawn aboard.
2. Building: Core, aim and edit grids, anchor, split, mass rebuilt.
3. Driving on water: helm, channels, engine, propeller, flap/wing as rudder and keel, HUD,
   chase camera, animated propellers. Boats.
4. Wheels. Cars.
5. Air: wings, flaps, balloons, thrusters, gyroscope. Planes, airships.
6. Damage: impacts break blocks, splits, hits on players and mobs.
7. Feel: sounds, particles (wake, dust, smoke, flame), build overlay, speed cues.
8. Survival: recipes, fuel, Codex guide (en, fr), lang, changelog fragment, architecture page.
9. Polish: bandwidth and many vehicles, chunk unloading, e2e smoke test, prefabs tuned.
