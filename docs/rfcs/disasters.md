# Natural disasters ("Les Grandes Colères")

**Status:** proposed, 2026-12-10, not built. Branch `feat/disasters` (worktree
`main-worktrees/disasters`). The study (vision, concept art, decisions) is the artifact "Les Grandes
Colères" (https://claude.ai/artifact/SmuvCdKLi1eJc428sn2VuW, private to the owner).

## Intent

The owner ordered "an ambitious feature: natural disasters — tsunamis, tornadoes, volcanoes in
eruption. They really destroy blocks, they have a real impact on the world. It must be absolutely
breathtaking and majestic, especially with the shaders: you should almost believe you are there."

Two deliverables: a vision artifact with concept art (French, for the owner), and a playable,
fully fledged proof of concept, ready to merge if all goes well. This document is the design of
the proof of concept.

Owner decisions so far:

- **Trigger: a command only, for now.** Natural occurrence in survival worlds (omens, shelters,
  rewards) is decided later, maybe never. Nothing in this design spawns a disaster on its own.
- The "how" is delegated ("be very ambitious, fear nothing").

## Goals

1. Three disasters, each complete from omen to scar: a **tornado**, a **volcanic eruption** (a
   volcano born in a field, growing and erupting) and a **tsunami** (the sea draws back, the wave
   comes, floods, recedes).
2. **Real, lasting change to the world**: torn-off blocks, a scar through forest and village, a new
   mountain, cooled lava fields, flooded and silted coasts. Saved like any edit.
3. **Majestic at High/Ultra shaders**: volumetric funnel and ash column, flying real blocks, a
   translucent breaking wave, glowing lava that blooms, a darkened local sky, lightning, camera
   shake, a sound that grows with distance. Acceptable (not broken, not ugly) at Low and Off.
4. **Multiplayer from the start**: the server is the truth for every block and entity; every
   player near sees the same disaster.
5. **Playable at speed**: no frame stalls, no network stalls, no 50 000 sounds in one frame. The
   world keeps simulating and other players keep playing.

## Non-goals (this PoC)

- Natural occurrence, warnings for survival, shelters, rewards, insurance: later (owner).
- Earthquakes, meteor showers, wildfires, blizzards, sandstorms: in the vision artifact only.
- A world rule that limits or forbids the destruction: the command is the opt-in (decision D3).
- Mod API access to disasters: later.

## Anti-goals (failure even if it works)

- A disaster that reads as a canned animation: the land must shape it (the wave runs up valleys
  and around hills, the lava follows the slope, the tornado's scar follows its real path).
- A disaster that freezes the game or the server, floods the network, or desyncs players.
- Effects that break the game's look: everything flying or broken is a real textured block; the
  phenomena are volumes lit by the game's own sun, sky and lightning.
- Wrecking far beyond what was asked: damage stays within the disaster's footprint.

## Constraints found in the code (main b7b145f63)

- **Block changes have no budget.** `ChunkMap::set_block` logs each change; the broadcast sends one
  `BlockUpdates` per client per tick on the reliable-ordered gameplay channel, uncapped (100k
  changes ≈ one 0.6–1.2 MB message that every other gameplay message waits behind). The client
  applies all updates in one frame and plays one `Sound::Break` per remote break
  (`client/src/audio/blocks.rs:118`).
- **Liquids are slow and never make sources**: water steps every 0.25 s with at most 4096 cells per
  step; lava every 1.5 s. A tsunami cannot be the voxel water simulation.
- **Weather is global** (`WeatherKind` Clear/Rain/Thunder) and only one scalar overcast darkens
  the sky. No local storm.
- **The water surface is never displaced** (normals only). A wave needs its own mesh.
- **Lava is not emissive**: its glow is block light ≤ 1.0, it never blooms.
- **No falling or flying block entities** exist; only primed TNT.
- **No particle system** beyond one ECS entity per particle (`portal/particles.rs`); rain is a GPU
  pass driven by vertex index (`precipitation/render.rs`), a good model.
- **Precedent for a shared push**: wind rivers live on `ChunkMap` (`wind_rivers()`), and the
  shared movement step (`shared/src/players/movement.rs:699`, `ride_wind`) reads them, so client
  prediction and server agree. Server-side `Player::launch`/`knock_back` reconcile too.
- **The Veil** (`client/src/world/clouds/veil*.rs`) is a raymarched volume pass after the opaque
  pass with a gyre, light shafts and a shade map: the model for funnel and ash volumes.
- **Block textures** are one `D2Array` (`BlockTextures.array`, `materials.rs:938`) with
  `BlockLooks` mapping a block to its layers: flying blocks can sample it.
- **Ordering gap**: liquid flow reads `changed_blocks()` before TNT runs in the same chain
  (`dispatcher.rs:352–357`); disaster edits must run before `liquid_flow_system` so water reacts.
- A protocol change adds a file to `crates/protocol/changes/` (no number to pick); a visible
  change adds a `changelog.d/` fragment; a new chat command regenerates `docs/reference/commands.md`
  (`just docs`).
- Owner rules: replies in French, repo in English; 8 cores; no full `just check`/`test-fast` on
  this machine (targeted tests, clippy, fmt, `just prepush`); `play` profile built at the end of
  each lot; no merge commits; no merge/push without the owner.

## Approaches

- **A. Scripted show.** Each disaster is a timeline played the same on server and clients; damage
  follows predefined shapes. Cheap, reliable, cinematic. Rejected: nothing emerges from the land,
  so it reads as canned (anti-goal 1).
- **B. Full physics.** 3D water, rigid-body debris, wind computed. Emergent. Rejected: server cost
  and bandwidth far beyond a multiplayer voxel game, months of work, majesty not guaranteed.
- **C. Hybrid (chosen).** A light physical core per disaster, where believability lives —
  an analytic vortex wind field for the tornado, a heightfield shallow-water simulation on the
  real terrain for the tsunami, slope-following lava channels, ballistic bombs and a heightfield
  gravity current for the eruption — inside a staged timeline (omen → rise → paroxysm → scar),
  with server-authoritative, budgeted block edits and client-side volumetric rendering.

The owner delegated the "how"; C is my call.

## Design

### 1. Command and lifecycle

- `/disaster <tornado|eruption|tsunami> [power 1–5] [distance]`, operator-only (the default for
  every command not in `OPEN_COMMANDS`). Power defaults to 3. The disaster is placed `distance`
  blocks ahead of the issuing player on the ground (defaults: tornado 140, eruption 120, tsunami:
  the open sea found along the player's facing, see §8), heading toward the player's side so they
  watch it come.
- `/disaster stop` **settles** the nearest active disaster to the issuer at once (`/disaster stop
  all`: every one): it jumps to a clean scar — lava it laid turns to basalt (obsidian by water),
  a drawn-down sea is refilled to sea level, flying blocks drop where they are, the volumes fade.
  It never leaves a half-done world. `/disaster list` names the active ones with their power, phase and distance.
- At most 3 active disasters per world; a fourth is refused with a message.
- The command answers in chat (lang keys, no literal text in code), e.g. "A tornado (EF4) is
  forming 140 blocks north-east."
- Each disaster runs **phases** with durations scaled by power: `Omen → Rise → Peak → Wane →
  Scar`. `Scar` is the tail where leftovers settle (lava cools, water drains) and the volumes
  fade; then the disaster ends.
- Active disasters are saved in a small `disasters.ron` beside the world's files (spec and phase
  only). When the world loads, each one **settles** at once as `/disaster stop` does: a crash or a
  restart never leaves a drained sea or lava that never cools. No chunk format change.
- **Module**: a new official module `rustcraft:disasters` (`assets/content/rustcraft/pack.toml`,
  `OFFICIAL_MODULES`), on in the full game; worlds that pick their own modules (mini-games, saved
  maps) do not have it, so an operator cannot wreck a reset map by mistake. The command is
  refused where the module is off.

### 2. Shared model (`shared/src/world/disasters/`)

- `DisasterKind { Tornado, Eruption, Tsunami }` (append-only), `DisasterId(u32)`.
- `DisasterSpec { id, kind, seed: u64, origin: IVec3, heading: Vec2, power: u8, start_tick: u64 }`
  — everything both sides need to compute the same timeline, path and fields.
- Pure, deterministic functions of `(spec, tick)`, unit-tested: `phase_at`, `tornado_centre`,
  `tornado_wind(spec, pos, tick) -> Vec3`, `cone_profile`, etc.
- `ActiveDisasters` stored on `ChunkMap` (like `wind_rivers`), so the shared movement step reads
  the tornado's wind and the tsunami's current for **predicted** pushes. The prediction is
  close, not exact: main has no tick both sides agree on for an input (an input carries the
  client's time), so the client evaluates the fields at its estimate of the server's tick and the
  server at the tick it simulates the input; the existing reconciliation (rewind and replay, as
  for a knock-back) absorbs the small difference. The fields move slowly (a tornado crosses a
  block in about 0.15 s), so the corrections stay small. If `feat/wall-movers` (inputs simulated
  at their `sim_tick`) reaches main first, use its tick and the prediction becomes exact.
- Shelter: the push on a player scales with exposure — full under open sky, a quarter with a solid
  block within 3 above the head, nothing underground (no sky within 8 blocks above). A cellar saves
  you; a flat roof helps.

### 3. Network

- One feature message `rustcraft:disasters` (`FeatureCodec`, version 1), so the core enums do not
  grow: `DisasterMsg::{ Begin(DisasterSpec), Phase { id, phase, tick }, Debris(Vec<DebrisLaunch>),
  TsunamiKeyframe { id, tick, grid }, End { id } }`.
- A client that joins or comes within range mid-disaster gets `Begin` plus the current state
  (phase, live debris, last keyframe).
- Range: sent to players within 768 blocks of the disaster (the sound and the column carry far).
- Block edits travel the existing `BlockUpdates` path, but **budgeted** (§4).
- One protocol change file, `crates/protocol/changes/natural-disasters.md` (the feature message
  `rustcraft:disasters` and its payloads).

### 4. Server: the director and the edit stream (`server/src/world/disasters/`)

- `Disasters` resource: active disasters, each a state machine driven at world ticks (20 Hz) in
  `SimulateStage::BlockChanges`, **before** `liquid_flow_system` so water reacts to new holes.
- **Edit stream**: disasters never call `set_block` in bulk. They push edits (position, new block,
  cause) into a queue drained under a **world-wide budget per tick** (start: 600 edits per world
  tick ≈ 12 000/s, tuned by measure), nearest-to-players first. At ≈ 8 B per update that is
  ≈ 96 KB/s per client in the worst second, in small per-tick messages: nothing waits behind them.
- Edits respect what an explosion respects: unloaded chunks are skipped, bedrock and blocks with no
  blast resistance never break, portals are refitted (`remove_unfit_portals`), containers drop
  their contents.
- **Client break sounds** are throttled generally (a fix that helps TNT too): at most a few per
  frame, nearest first, the rest dropped; a disaster plays its own bed of crashes instead.
- Entities: mobs, dropped items and primed TNT are pushed by the same fields server-side
  (velocity), players by the shared step (§2); damage by debris hits, lava, burning and drowning
  uses the existing damage paths.

### 5. Flying debris (common to all three)

- A removed block may become a **flying block**: `DebrisLaunch { id, block, from: Vec3, velocity,
  spin, tick, mode }`, `mode` = carried by the vortex, ballistic (bombs, blast), or floating
  (carried by the tsunami current).
- Kinematics in `shared` (fixed 20 Hz step, gravity, drag toward the local field velocity),
  computed on both sides from the launch; only launches travel the network.
- The **server** decides the landing against its map: it places the block when it lands on a solid
  top in free space (piles of planks and logs beside the scar — the aftermath picture), turns it
  into an item drop sometimes, or shatters it (nothing left, a sound) on a wall. A disaster's
  **footprint** is its damage area plus a landing ring of 48 blocks around it; flying blocks are
  launched so that they land inside it, and nothing outside the footprint ever changes. Magma bombs land as
  magma and set fire around. Landed debris hurts a player it hits.
- The **client** draws all live flying blocks of a disaster in one instanced draw: unit cubes
  sampling `BlockTextures.array` by layer (faces from `BlockLooks`), lit like chunks, tumbling;
  a cap of live debris per disaster (start: 500 per disaster on the client, server sends no more).
  A client-side landing just hides the cube; the server's block update shows the result.

### 6. Rendering common (`client/src/world/disasters/`)

- **Disaster volumes pass**: one fullscreen raymarch pass modelled on the Veil pass (after opaque
  and sky, before transmissive, depth-tested), over a small storage buffer of analytic volume
  primitives written each frame: funnel, debris skirt, wall cloud/mesocyclone, ash column with
  umbrella, pyroclastic billows, steam vents, spray mist. Density = shape × 3D noise advected by
  the primitive's own motion (twist, rise, roll). Lit by the sun with a few light steps, by the
  lightning flash, and by internal emission (crater glow, lava under ash). Steps by
  `ShaderQuality`; the pass reads `GraphicsSettings` (adaptive quality), not the ceiling.
- **Low/Off fallback**: simple meshes (a twisted cone with a scrolling texture for the funnel, a
  stack of billboard puffs for the plume), no raymarch. Off has no HDR: tune for LDR too.
- **Local sky**: the client darkens and tints the sky, fog and light around an active disaster —
  `effective overcast = max(weather overcast, disaster darkening at the camera)`, plus a tint
  (tornado green-grey, eruption rust, tsunami a pale bright haze). The storm of a tornado is
  **local**: the client rains within its reach (`effective rain = max(weather, local)` in the
  precipitation pass) and the server sends lightning strikes around it; the world's weather is
  never changed.
- **Glowing lava**: in HDR presets, lava, magma and fire faces emit above 1.0 so they bloom
  (a per-face emissive flag from the mesher for blocks that glow). This changes all lava in the
  game for the better; it is a visible change (decision D6).
- **Moving lights**: crater glow and lava fountains light the terrain through the held-light
  mechanism (`held_lights.rs`, extended with a few disaster slots), which works in caves too.
- **Camera**: a continuous rumble (`CameraShake` trauma by distance and phase), blasts as kicks;
  honours `reduce_motion` (shake divided by 4).
- **HUD**: the boss bar shows the nearest disaster's name, power and phase progress while within
  range (reusing `ui/hud/boss.rs`).
- **Audio**: spatial loops and one-shots synthesized like the weather's
  (a new `disaster_sounds` target of `tools/assetgen`, beside the weather's): tornado roar (the "freight train", low-passed with distance),
  debris rattle, eruption rumble bed and blasts, lava fountain hiss, tsunami distant roar, crash
  and rushing water. Thunder reuses the weather's.

### 7. Tornado

- **Timeline (power p = EF1–5)**: Omen 25 s (sky darkens and greens, wall cloud forms and turns,
  rain and lightning, wind rises) → Rise 12 s (funnel descends, dust whirl touches down) → Peak
  60–150 s by power (travels, tears) → Wane 15 s (rope-out: the funnel thins and snakes) → Scar
  15 s (sky clears).
- **Path**: from the origin, heading toward the issuer's side, a seeded smooth random walk at
  4–8 blocks/s; it follows the land (it may climb hills, slow in forests). Deterministic.
- **Wind field** (`tornado_wind`): a Rankine vortex — tangential speed rising linearly to `V(p)` at
  the core radius `R(p)` (start: R = 6 + 3p blocks, V = 20 + 12p blocks/s), then falling as R/r;
  radial inflow near the ground (≤ 20 blocks up); updraft in and around the core growing with
  height. Read by players (shared step), mobs, items, debris.
- **Damage**: each world tick, sample columns in the damage disk (≈ 1.6 R); in each, find the top
  exposed blocks and test the local wind against a **wind resistance** derived from the block's
  content (hardness and blast resistance: leaves, plants, snow, glass, wool < planks, logs, dirt,
  sand, gravel < stone, bricks < obsidian, bedrock never). Torn blocks become debris (up to the cap)
  or vanish. Grass is scoured to dirt; at EF4+ the top soil layer goes too. Trees are uprooted
  (logs and leaves of a tree go together when the trunk base goes).
- **Visuals**: funnel (condensation, narrower at the bottom, twist rising with height), debris
  skirt (brown dust ring at the base, thick with flying blocks), wall cloud and a striated rotating
  mesocyclone above (a local cloud disc), rain curtain on its rear side (global rain plus a local
  dense shaft volume), lightning nearby (server strikes around it, the world's weather
  untouched).

### 8. Tsunami

- **Placement**: along the issuer's facing, the command looks for open sea (≥ 6 deep over a
  stretch ≥ 32 blocks) within 300 blocks; none → refused with a message. The wave comes from the
  sea toward the issuer's coast.
- **Domain**: a square grid of 1-block cells (start: 384 × 384) spanning sea and land, bed height
  per cell = top solid block (buildings and trees count: water goes around houses until it breaks
  them). Sea cells start at sea level.
- **Simulation**: a heightfield shallow-water model (virtual-pipes method: stable, mass-conserving,
  handles wet/dry), fixed step, in `shared`. The offshore edge is forced by an **N-wave**: trough
  first (the sea draws back for 20–40 s), then the crest (start: amplitude 6 + 5p blocks), then
  a long tail. The land shapes everything: run-up into valleys, shadow behind hills, backwash.
- **Truth and sync**: the server runs the simulation, decides the damage and is the truth for
  players (current, swimming, drowning). Each client runs the same shared simulation from the same
  snapshot (bed grid sent once, compressed) for smooth motion, and the server sends a compressed
  depth **keyframe** twice per second that the client blends toward, so drift never shows. Bed
  changes (a house broken) reach the client late and only through keyframes; that is accepted.
  The client predicts the current and the swimming from its own simulation; in the chaos of a
  wave a small correction now and then is acceptable (no exact lockstep).
- **Voxel coupling**:
  - Drawdown: where the simulated surface drops below the voxel sea, the server removes the voxel
    water above it — the seabed is really exposed, boats really lie on sand.
  - During the wave, the rendered sheet is the simulation; voxel water stays where it was.
  - At the end: the server rewrites the domain's voxel water — the sea back to sea level, water
    source blocks left in land hollows deep enough (lagoons), everything else drained.
- **Damage**: on wet land cells, the momentum flux (depth × speed²) is tested against wind
  resistance (same table, scaled) for the blocks in the water column; weak blocks break and become
  floating debris carried by the current, deposited where it slows. Sand is carried inland and
  deposited as a layer where the flow slows (the silted aftermath).
- **Players and mobs**: pushed by the current (shared step for players), they can drown; boats
  are carried.
- **Visuals**: one displaced grid mesh (LOD rings around the camera) reading a height texture
  uploaded from the client simulation each frame; a water material reusing the game's water
  shading (Fresnel, refraction from the transmission texture, sky reflection), with thin-crest
  translucency (light through the wave), foam where the surface breaks (steep slope, converging
  flow), spray and mist volumes at the front. The sheet hides where it matches the voxel sea (no
  z-fighting). Sound: distant roar growing, the crash, rushing water.

### 9. Eruption

- **Placement**: `distance` ahead on the ground, preferably flat land (a volcano born in a field).
- **Timeline (power 1–5)**: Omen 30 s (rumbles and small shakes, steam vents, ground fissures
  glowing as magma lines, birds flee) → Rise: opening (a blast digs the vent, blocks thrown) then
  growth 60–150 s (cone swells, lava fountains, bombs) → Peak 60–120 s (Plinian column, volcanic
  lightning, pyroclastic flows, lava rivers, ash fall) → Wane 30 s (column collapses into steam) →
  Scar 90 s (lava cools, steam lingers).
- **Cone**: the mountain swells self-similarly: `cone_profile(r, t)` gives the target height (start:
  final height 16 + 8p blocks, base radius 1.8 × height, a crater at the top); each tick the
  stream adds the cells between the old and the new profile (a thin shell over the whole surface),
  of basalt, cinder and magma near the vent. Bombs falling on the cone are only the visible part
  of its growth.
- **Lava rivers**: from the crater rim, flow fronts walk downhill (steepest descent with inertia
  and seeded noise), laying lava 2–4 wide at 1–2 blocks/s; behind the front the surface crusts
  into basalt from the edges, the core stays lava longer; obsidian where it meets water; fire to
  flammables beside it.
- **Bombs**: ballistic debris of magma blocks; on landing, magma and fire, a small crater at power
  4–5.
- **Pyroclastic flows** (Peak, 1–3 pulses down sectors of the cone): a heightfield gravity current
  rolling downhill fast, burning: leaves gone, logs charred, grass ashen, players and mobs inside
  burned. Drawn as billowing volumes following the front.
- **Ash**: a new **volcanic ash** block laid as a blanket over top surfaces within a radius
  (thicker near the cone), the sky rust-dark under the umbrella, ash flakes falling (the
  precipitation pass with an ash look, local).
- **Volcanic lightning**: bolts inside the column (the lightning renderer at local positions).
- **New content** (data, `assets/content/rustcraft/`): `volcanic_ash` (laid on surfaces, shovel),
  `charred_log`, `cinder` (cone rock), textures from the Pixel Perfection pack when it has them,
  else drawn in its style (`docs/how-to/add-a-block.md`).

### 10. Performance budgets (starting values, tuned by measure)

- Server: edit stream 600 edits/world tick world-wide; tornado sampling ≤ 2 ms/tick; tsunami
  simulation ≤ 3 ms/tick for 384²; eruption ≤ 1 ms/tick plus edits.
- Network: ≤ 100 KB/s per client at the worst second including keyframes.
- Client: volumes pass ≤ 2.5 ms at High on the owner's GPU; flying blocks ≤ 500 per disaster in
  one draw; tsunami simulation ≤ 2 ms/frame; no frame over 50 ms caused by a disaster's edits.
- Timed with `perf_scope!` so the perf report shows them.

### 11. Testing

Unit (shared): the vortex's tangential speed peaks at the core radius and falls outside; inflow
points inward near the ground; the path is the same for the same seed; the cone never lowers; the
shallow-water step conserves water and never goes negative; a wall shadows the land behind it;
debris on a floor lands.

Server (`server/tests/it` and `--lib`): a non-operator is refused; `/disaster tornado` creates one
and `stop` ends it with an `End`; leaves go before stone under the same wind; nothing changes
outside the footprint; the edit budget per tick is never exceeded; an eruption raises the ground
and its lava cools to basalt; a tsunami exposes seabed, floods beyond the beach, and leaves the
sea at sea level when it ends.

Client: a `Begin` creates the disaster's visuals and an `End` removes them; one end-to-end smoke
test per disaster kind runs the command and plays a while without panic; review snapshots
(`UI_SNAPSHOTS`) to look at, never goldens. In-game pictures for the artifact with `e2e::places`
stands (`command /disaster …`).

### 12. Lots

1. **Foundation**: shared model and messages, command, director, edit stream, client break-sound
   throttle, flying blocks (shared kinematics, server landing, client instanced draw), volumes pass
   skeleton, local sky, camera rumble, boss-bar HUD, audio hooks.
2. **Tornado**.
3. **Eruption** (with glowing lava and the new blocks).
4. **Tsunami**.
5. **Finish**: sounds synthesized and mixed, Low/Off fallbacks checked, perf measured and budgets
   tuned, in-game pictures, a `changelog.d/` fragment, `docs/FEATURES.md`,
   `docs/reference/commands.md` (`just docs`), a Codex guide page, the artifact updated with
   in-game pictures.

Lots 2–4 depend on 1 and not on each other. If time runs short, the order of value is tornado,
eruption, tsunami (the most expensive). Each lot ends with the `play` build so the owner can try
it with `just play` in the worktree.

## Calls I made (the owner may overturn any)

- D1 Hybrid approach C.
- D2 One command `/disaster`, operator-only, placed ahead of the issuer; max 3 at once.
- D3 No world rule for destruction in the PoC: the command is the opt-in.
- D4 Shelter scales the push (open sky full, roofed quarter, underground none).
- D5 Flying blocks land as real blocks (piles beside the scar, inside the footprint), sometimes
  items, sometimes shatter.
- D6 Lava, magma and fire bloom in HDR presets everywhere in the game.
- D7 The tornado's storm is local (rain, darkness, lightning near it); the world's weather is untouched.
- D8 Tsunami: client re-simulates for smoothness, server keyframes twice per second.
- D9 `/disaster stop` settles cleanly; an active disaster is saved as a record and settles at load.
- D11 A new official module `rustcraft:disasters`, on in the full game, off in mini-games and saved
  maps.
- D12 Pushes are predicted closely, not exactly, until inputs carry a shared tick.
- D10 New blocks: volcanic ash, charred log, cinder.

## Left to the builder

Exact numbers (all "start" values above), the noise functions of the volumes, the LOD scheme of the
wave mesh, the format of keyframes and bed patches, the instancing layout of flying blocks, how
the volumes pass shares code with the Veil, how held-light slots are extended.

## As built (where the PoC parts from the above)

- The command takes a fourth argument, `seconds`: the disaster starts that many seconds in, to
  see or test a late moment at once. `DisasterSpec::start_tick` is therefore an `i64` (a start
  before the server's first tick).
- `/disaster stop` settles every active disaster, not the nearest one; there is no `stop all`.
- The new blocks live in `assets/content/rustcraft/disasters.ron` (base content, not a pack).
  Pixel Perfection has no ash, cinder or charred log, so their textures are drawn by
  `tools/assetgen/generate_volcanic.py`.
- The tsunami looks for open sea along the facing first, then every 22.5° around, up to behind
  the issuer, so a player who faces inland still gets one when the sea is near.
- The tsunami's water is a shared heightfield (cells of 2 blocks, 192², 384 blocks across) that
  floods only from the open sea (a flood fill from the domain's edges under the sea level):
  lakes and caves inland stay dry. Inside the domain the voxel water does not flow while the
  tsunami lasts (`ActiveDisasters::holds_water`); the server drains the exposed seabed and
  refills it, with lagoons, at the scar. The crest is forced whole in the middle of the sea edge
  and fades toward its sides, so no wall of water stands along the sides of the domain. A cell
  of the sea is laid bare (its voxel water drained) once its surface fell a block under the calm
  sea and less than 1.5 blocks of water are left: the sheet draws that water over the seabed.
  The client draws the wave as one grid mesh with a transparent `StandardMaterial`, hidden over
  the calm voxel sea and fading at the edges of the domain; swimming and the eyes under water
  read the heightfield too.
- The ash never falls on the cone (it striped its steps pale).
- The lava never flows on its own within an eruption's footprint while it runs
  (`ActiveDisasters::holds_lava`): its rivers are its flow, and lava the voxel flow had run down
  the cone outlived the cooling, for good after a restart (the flow is not saved). When it
  settles, its lava, crusted or not, cools at once rather than through the edit stream, and the
  blocks still flying fall straight to the ground instead of staying in the air.
- Nothing an eruption lays stays in the air: a bomb or a block that crashes into a wall comes
  down at its foot, and nothing comes to rest on leaves (a pyroclastic flow takes them). The
  bombs dig no crater (a cell taken from under the growing cone, or from under a block beside
  it, left that block in the air), and the fires they light go out when the eruption settles.
  The edit stream reads an edit decided on a cell against the edit already waiting there (a
  fire lit on a cell the cone is about to fill no longer takes its block).
- An engine fix came with the eruption: a meshing task re-requested before it finished never
  showed its meshes, so a group of chunks under constant edits (a growing cone) stayed invisible.
  A mesh more than 250 ms old is now shown even when a newer one is on its way
  (`client/src/world/rendering/render.rs`).
