# Space, wave 1: Floating

Status: ordered 2026-12-10, being built on `feat/space`.

The first wave of the space extension studied in "Franchir la Voûte" (French artifact:
https://claude.ai/artifact/YbJtJqqEpBXv3RQgZ1MBxG). On 2026-12-10 the owner answered the study
with "lance l'implémentation": every recommendation D1–D8 of the study is a decision, and this
wave starts now. In short, space will be the top of our own world (one map: la Voûte from
y 400 to 1 500, then the Void up to y 8 000), bodies are rounded cubes whose gravity has six
directions, flight keeps momentum with dampeners, and survival in the void is air, suit and
sealed rooms. Those later waves (Rising, Living, Linking) are not built here.

This wave needs nothing from the vehicles of `feat/vehicles`. It gives the game:

1. **Weight**: gravity gets a strength, and a body may weigh nothing (drifting).
2. **Bodies**: rounded-cube gravity fields (the moons of later waves), first used by
   **sky islets**: rounded cubes of stone floating at the clouds' height in the world, each
   with its own gravity, walkable on all six faces.
3. **Jetpack** and **magnetic boots**, two accessories for weightlessness.
4. **The Room Without Up** (fr "La Salle sans haut"), a zero-g arena game of the official
   network.

Everything stays in the shared simulation: deterministic, predicted by the client, checked by
the server, the same rules on both sides, with no randomness and no wall-clock time.

## Goals, non-goals, anti-goals

Goals: feel weightlessness for real (momentum kept, push off walls, drift, stick with boots);
walk around a small floating world and see the view follow the edge; a reason to go up there in
survival (meteoric iron, native gravity crystals); an arena that is fun with friends.

Non-goals of this wave: altitude-faded gravity and the Voûte (wave 2), rockets and ships (wave 3,
on the vehicles), air and suits (wave 3), free camera roll (deferred: the camera stays yaw/pitch
in the frame of the last gravity; the boots are how a drifter changes its up), mobs walking on
islets' sides (mobs never spawn on islets).

Anti-goals: a body that falls through an islet or tunnels at speed; a client and a server that
disagree on weight (rubber-banding); a jetpack that replaces Creative flight in the world's full
gravity; content tests frozen on today's numbers.

## 1. Weight

`Player::gravity` stays one of six directions. A new **weight** (`f32`, the share of the
world's gravity, `GRAVITY = -30`) says how strongly it pulls: 1 in the world, a share of it in a
body's field, 0 in a weightless zone. It is computed each input from the map, like the gravity
(never sent as a free value the client could choose), by one function beside
`crystals::select_gravity` that both sides call:

- a lit gravity crystal's field: 1;
- else a body's field (section 2): the body's strength times its falloff;
- else a zone (`ZoneGravity`), which gains a variant `Weightless`: weight 0, the gravity kept;
- else the world: 1.

Every place the simulation applies `GRAVITY` to a player scales it by the weight (the two halves
of `apply_vertical_velocity` / `finish_gravity`, the glide, the jump formulas only where a lower
gravity must give a higher jump: the jump velocity stays the same, so at 0.5 the jump is twice as
high). Swimming keeps the world's water rules.

**Drifting** is weight below `DRIFT_WEIGHT` (a small share, say 0.02):

- the velocity is kept on all three axes (no braking, no ground), capped at `DRIFT_TOP_SPEED`
  (60 blocks/s, the study's cap);
- no `on_ground` (but magnetic boots, section 3), no coyote, no fall distance, no landing damage;
- without a jetpack the walking keys do nothing; a press of jump while the body touches a block
  on any side **pushes off** along the look at `PUSH_SPEED` (about the walking speed), the
  ballet of the zero-g rooms;
- a body that hits a wall loses the velocity into it (the collisions stay those of the box);
- `is_terrain_loaded_toward` and the server's matching hold need some direction: a drifter needs
  its own chunk and the chunk along its velocity loaded, not the one under its feet;
- the box stays the standing box along the last gravity (no tucked cube in this wave).

Mods and kits: `ZoneGravity::Weightless` is declared like any zone. A worldgen mod may declare
zones without a sky well (today `ask_zones` is only called for packs with one).

## 2. Bodies and sky islets

A **body** is a rounded cube: centre (a cell), half size `h` in blocks, exponent 4 (the
superellipsoid `|x|⁴ + |y|⁴ + |z|⁴ ≤ h⁴`), a strength (share of g) and a field reach (about
1.6 × `h`, in the same norm). For a point in its field:

- the gravity is toward the face of the **dominant axis** of `point − centre` (the largest
  absolute component); an exact tie keeps the current gravity; and a body keeps its current face
  while the dominant component is not clearly larger (the sticky share of the `Outward` zones,
  so that it does not flicker on an edge);
- the weight is the strength, full up to the surface (`h` + 1) and falling linearly to 0 at the
  reach;
- the turn re-anchors as the crystals' (`reanchor_where`): a quarter turn keeps the feet, a half
  turn the centre, nudges up to 0.6 blocks, and a flip is taken only if the new place chooses
  the new gravity again. The view follows (`gravity_turn`): walking over an edge, the look goes
  on along the new face.

Order of precedence: crystals, then bodies, then zones, then the world.

**Sky islets** are the bodies of this wave. They are a deterministic function of the world seed
in `shared` (as `lair::centre`), so the client and the server know them without a message:

- at most one islet per region of the world (a few hundred blocks), not every region, none near
  the spawn's column, centres at the clouds' height (around y 190–240, so that they show from
  hills and mountains and from the ground at a distance), half size about 8–18;
- strength about 0.5 g: a jump goes twice as high;
- built by the server's generator before its early return for high chunks: a stone core, dirt
  and grass on all six faces (grass whose up is the face's), a few trees standing on the top face
  only, meteoric iron ore inside, and a native gravity crystal at the heart. The crystals of the
  islet are not needed for its gravity (the body gives it);
- their chunks must load from below: the vertical reach of a player under or near an islet
  extends to it (the sky wells' reach mechanism or an equivalent), so that it is seen from the
  ground nearby and from the air;
- dropped items and arrows on an islet fall to its faces (`body_gravity` asks the bodies); mobs
  do not spawn on islets.

Reaching one in survival: pillar up and the grapple, the Rocket Boots, wings from a mountain.

## 3. Jetpack and magnetic boots

Two accessories of `docs/rfcs/accessories.md`, each with its `AccessoryMove` (append only), its
`WorldRules`/`ForbiddenMoves` switch (`jetpacking`, `magnetising`), item, recipe, texture, lang
(every language of `assets/lang/`), Codex entry, and HUD.

**Jetpack** (fr "réacteur dorsal"), `jetpack`, back slot (it takes the wings' place).

- It pushes only where the weight is below `JETPACK_MAX_WEIGHT` (0.6, above the islets' 0.5): never in the world's
  full gravity, so it does not replace Creative flight or the Rocket Boots.
- Thrust `JETPACK_THRUST` (about 15 blocks/s²) along the camera's forward / right (the walking
  keys, full 3D) and the frame's up / down (jump / sneak).
- **Dampeners**, on by default: with no thrust key held, they brake the velocity toward zero at
  the same rate, without overshoot. A new key toggles them (`NetworkAction::ToggleDampeners`,
  default X): off, the body coasts on its momentum.
- Fuel: `JETPACK_FUEL_MS` of thrust or braking (about 30 s), refilled while the weight is at
  least `JETPACK_MAX_WEIGHT` and the body stands, as the Rocket Boots refuel; a gauge on the HUD.
- Seen and heard: small flames from the nozzles along the thrust, a hiss; others see them.

**Magnetic boots** (fr "bottes magnétiques"), `magnetic_boots`, passive slot.

- Only while drifting or in a weak field (weight below `JETPACK_MAX_WEIGHT`).
- When the box meets a block on one of its six sides, the gravity turns toward that side
  (re-anchored as above) and the body is **stuck**: it walks there as at weight 1, its view
  turning as at a crystal.
- It stays stuck while the face under its feet holds (a block within a short step); walking off
  the edge, or a press of jump (a normal jump, then drifting), lets go.
- A clank when they catch.

Recipes use **meteoric iron** (`meteoric_iron` ore in the islets, smelted to `meteoric_iron_ingot`),
so the islets are the way to them. Textures from the Pixel Perfection pack where it has one
(`docs/TEXTURES.md`), else drawn in its style.

## 4. The Room Without Up

A game pack `games/weightless` on the minigame kit (pattern of `games/arena`, `docs/MINIGAMES.md`):

- the map: a hollow cube room (about 40 blocks inside) in a void world, its walls of a few
  materials with cover blocks floating inside, one `Weightless` zone holding the whole room;
- the kit lends a locked loadout: jetpack, magnetic boots, a bow and arrows, a light weapon;
- the mode: two teams start on opposite walls; a hit freezes the struck player (it drifts,
  unable to thrust, for a few seconds) and an arrow kill counts; first team to N eliminations, or
  most when the time ends (rounds as the kit does them); no fall damage (none exists there);
- listed in the lobby and the hub's catalogue like the other games (`hub/network.example.toml`),
  with its lang keys.

## Protocol and saves

The new zone variant, the new `NetworkAction`, the new accessory moves and the new `Footwork`
state are protocol changes: one file in `crates/protocol/changes/`. The weight is derived, never
saved. New items and blocks are data.

## Tests (behaviour, not numbers)

- weight: a weightless body keeps its velocity; it never lands nor takes fall damage; a push-off
  goes along the look; the cap holds; under every gravity alike;
- bodies: the dominant face wins, a tie keeps, an edge walk turns the body and keeps it on the
  islet, a flip that would bounce back is refused, the weight falls to zero at the reach and is
  full at the surface, a jump on an islet rises higher than in the world;
- islets: the same seed gives the same islets on both sides; none at the spawn; every islet's
  heart is inside its body; its chunks are generated above the early-return height;
- jetpack: no thrust at full weight; dampeners stop a drifter without overshoot; fuel runs out
  and refills; rules forbid it; boots: a drifter that touches a wall sticks to it and walks; a
  jump lets go;
- arena: a pack test that a joined player is weightless in the room and holds the kit.

## Lots

1. **Weight**: weight, drifting, `Weightless` zones, zones without a sky well, protocol file.
2. **Bodies and islets**: the field, the islets from the seed, generation, vertical reach,
   items, meteoric iron, native crystal.
3. **Jetpack and boots**: the two accessories end to end, the X key, HUD, effects, Codex.
4. **The Room Without Up**: the game pack and its listing.
5. **Polish**: in-game pictures, changelog fragment, this document's "As built", play build.

## As built — lot 1 (Weight)

Built on `feat/space`, 2026-12-10.

**Constants** (`shared/src/players/constants.rs`): `DRIFT_WEIGHT` 0.02, `DRIFT_TOP_SPEED` 60
blocks/s, `PUSH_SPEED` 5 blocks/s (a walk).

**The one choice of a pull.** `shared::gravity::Pull { gravity, weight }`, and
`crystals::select_pull(map, point, current) -> Pull` in `shared/src/world/crystals.rs`: a lit
crystal's field whole (`crystal_gravity`), then the zones (`Zones::pull`), then `Pull::WORLD`.
`select_gravity` and `body_gravity` are now its `.gravity`; `crystals::body_pull(map, centre,
half_size) -> Pull` is the small bodies' (the world's in a liquid). Lot 2 puts the bodies' field
in `select_pull`, between `crystal_gravity` and `map.zones().pull(..)` (the comment marks the
place), returning `Pull { gravity: face, weight: strength × falloff }`; it must also teach the
fast path of `body_pull` (`!has_crystals() && zones().is_empty()`) about the bodies.

**The player's weight.** `Player::weight` (`f32`, `#[serde(skip)]`, not in the
`MovementState`, never sent): `movement::weight_at(player, map)` (the `select_pull` weight at its
centre under its gravity, 1 when its box touches a liquid) sets it at each input, in
`move_player` before the terrain check and again after a crystal turn, and at the top of
`move_in_frame`. A client that resumes from the server's state therefore weighs the same as the
server (a test resumes a drifter with a stale weight of 1). `Player::drifts()` (weight under
`DRIFT_WEIGHT`, not flying) and `Player::felt_gravity()` (`GRAVITY × weight`) are what the rest
reads.

Scaled by the weight: both halves of the gravity (`apply_vertical_velocity`, `finish_gravity`),
the glide, `wings::ride_wind`, the dash of a lunge and its ground pull (`air_moves::dash`),
`ether::levitate` and `lay_bridge`, the zipline's pull, the apex a mantle foresees, the grapple
release path of the HUD, and the fall distance (`move_vertically` counts each block fallen times
the weight: the height of a fall in the world's gravity ending at the same speed, so a fall in a
weak field hurts as its impact speed says). Not scaled: every jump velocity (jump, jump boost,
Spring Soles, slam bounce, bounce cap, wall-kick, air jump): at weight w a jump rises 1/w as
high. Swimming keeps the water rules (weight 1 in a liquid). Riding keeps the mount's (the mount
is a mob).

**Drifting** (`move_in_frame`, `drift`): the walking keys give no direction, no sprint; the
glide, the slide, the dodge, the Dash Bracer, the slam, the plunge, the Rocket Boots, the Down
Cape, the air jump, the wall-kick, the ice axes, the ladder, the rising columns and the mantle
are off (a slam, a plunge or a dash under way ends). The Gust Bellows still blow (their recoil
is the one way a drifter changes its velocity in this lot, with the push-off and the grapple).
The tiny weight under `DRIFT_WEIGHT` still pulls, whole before the move. A press of jump
(buffered) while the box touches a block within `WALL_REACH` on any of its six sides sets the
velocity to the look times `PUSH_SPEED` (the press is spent while held). The velocity is capped
at `DRIFT_TOP_SPEED` along any way before the move (`move_vertically` skips its rise and fall
caps for a drifter); what it bumps into stops the velocity into it, and a drifter is brought
against the block it meets (`approach`, by halves of the step) so that it touches it and can
push off. After the move: no `on_ground`, no landing (`fallen` is none), no coyote time, no fall
distance.

**Terrain.** `movement::terrain_held_by(player) -> [IVec3; 2]` and
`is_player_terrain_loaded(player, map)`: its own chunk and the one along its gravity, or, for a
drifter, the one along the axis it goes fastest along (its own when still). Used by
`move_player`, the client's `local_player_is_simulated` and the server's `held_by`.

**Zones.** `ZoneGravity::Weightless` (shared), `zone-gravity.weightless` in
`crates/modapi/wit/modapi.wit` (API 0.3.0 kept, as the additions of `docs/MODS.md`'s rule;
the packs must be rebuilt), converted in `server/src/mods/worldgen.rs`. The server now asks
`zones` of every worldgen: a pack that lowered no column sends them in a well of no cell
(`SkyWell::of_zones`, through `with_zones`), so they reach the clients in the same
`AuthRegisterResponse::sky_wells`. A zone's `reach` still needs a real well (`WellColumns::of`
keeps nothing without a lowered column).

**Small bodies and mobs.** Dropped items have no gravity in a weightless zone: the air drag
stops a thrown one where it is, and it floats. Arrows, embers, pearls and fishing floats
(`arrow::pull_on`) fly straight. Mobs keep the world's weight (a mob brought in falls) and none
spawns in a weightless zone (`spawning::spawn_at`).

**Protocol**: `crates/protocol/changes/weightless-zones.md`. **Client cue**: none in this lot.

**Deviations**: the push-off replaces the velocity rather than adding to it (a hand that grabs
and pushes); the weight is the world's in a liquid; the walls of a drifter are approached by
bisection, which a walker does not get.

## As built — lot 2 (Bodies and sky islets)

Built on `feat/space`, 2026-12-10.

**Bodies** (`shared/src/world/bodies.rs`). `Body { centre, half, strength }`: the cells whose
centres are nearer the middle of `centre` than `half` in the norm `(|x|⁴ + |y|⁴ + |z|⁴)^¼` (so a
face's surface lies half a block inside `half`); the field reaches `REACH_SCALE` (1.6) × `half`.
The gravity is toward the middle along the dominant axis (y, then x, then z among equals); the
current gravity is kept while it pulls toward the middle along an axis at least `STICKY` (0.8)
of the dominant one, an exact tie included. 0.8 rather than the `Outward` zones' 0.6: at 0.6 a
walker going over a rounded edge stepped down most of the side before turning; at 0.8 it turns
on the curve of the edge, and the quarter turn (feet kept) carries its centre across the
diagonal by 1.3 blocks, so that the new face holds. The weight is the strength up to
`half + 1` (a body standing on any face is within it), then falls linearly to 0 at the reach,
where the field ends. `ChunkMap::bodies` (`Bodies`: bodies given one by one, for the tests and
later moons, and the islets of the seed); `select_pull` asks it between the crystals and the
zones, and the fast path of `body_pull` skips it unless `Bodies::may_reach` (a point between the
heights of the islets' fields, a range check). The turn and its refusals are the crystals'
(`regravitate`, `reanchor_where`), unchanged.

**Sky islets** (`SkyIslets`, `WorldGenSettings::bodies(seed, terrain)`): every kind of world but
the void. Regions of `REGION` 320 blocks (a multiple of the chunk), one islet in half of them
(drawn by `splitmix64` from the seed and the region), its centre at least 48 blocks inside it
(more than the widest field, 29: a point asks the islet of its own region only, and fields never
meet). Half size 8 to 18, `STRENGTH` 0.5. The islets float above the clouds the client draws (y 192
to 196, `CLOUDS_TOP`, which the client's clouds check at compile time): an islet of half size
`h` is drawn with its centre from `CLOUDS_TOP + CLOUDS_MARGIN (4) + h` up to 40 blocks higher
(`lowest_centre`, `DRAWN_SPAN`), so that its lowest cell is 5 blocks over the clouds and its
vines clear them (y 208–248 for the smallest, 218–258 for the largest). A first version drew
the centres from y 196 to 236 whatever the size, and the clouds sliced through the islets. An
islet whose field would come within `CLEARANCE` (32) of the highest ground under it (read from
the noises every 8 blocks, the sea's surface at least) is raised, and dropped if that puts it
over `HIGHEST_CENTRE` (y 278: its trees then end at y 304, in the 16th chunk over the sea's,
`BODY_VERTICAL_REACH`, which a test checks); none whose
field comes within `SPAWN_CLEAR` (192 blocks) of the origin's column, where the spawn is looked
for first. The ground is read with the `TerrainNoises` both sides have (the client's are those it
finds the biomes with), so each region's islet is worked out once per process when first asked
and kept (`Mutex<HashMap>`). The server's `WorldGenerator` owns the `Bodies`, and
`load_generator` gives them to the `ChunkMap`; the client sets them from the seed and its noises
on `AuthRegisterResponse`, beside the wind rivers. No message carries them: no protocol change.

**Generation** (`server/src/world/generation/islets.rs`). `engine_chunk` is now the ground
(`ground_chunk`, the former body with its early returns) then `place_islets`: a range check of
the chunk's heights (`islet_cells_meet`), then the one region's islet, then its box. Inside: a
hollow of 3 × 2 × 3 at the heart with a lit native gravity crystal on its floor
(`Crystal::block(Down, true)`); stone with balls of `meteoric_iron_ore` (2 + h/4 veins);
dirt within 3 of the surface in the upper half; on the surface, grass where the face is the top
and the cell over it is open; moss down the sides to a wavy line a quarter of the half size
above the centre (± 3); bare stone below it and under the islet, with patches of moss (22 % per
3-block cell). **Grass is not turned**: a block has only a horizontal direction, no up, so
grass on a side would show its side texture in stripes and under the islet its dirt; moss is
the turf of the sides. A first version put moss on the whole skin: in the pictures it read as a
green cube, not a rock; the stone under the turf is what makes it a floating rock. Over
the top: tall grass, dandelions and poppies, and 1 + h/6 small oaks (trunk 4–5, crown 2 over it)
well inside the top face; under the underside, cave vines of 1–3 blocks. `ISLET_ABOVE` 8 and
`ISLET_BELOW` 4 bound them.

**Meteoric iron**: `meteoric_iron_ore` (ores.ron, iron's hardness and tier, drops itself),
`meteoric_iron_ingot` (materials.ron), smelting ore → ingot (recipes.ron), names and Codex
entries in `en` and `fr`.

**Reach** (`ChunkReach::bodies`). The vertical render distance (8) does not reach an islet from
the ground. A reach now takes the boxes of chunks of the bodies (decorations included) whose
columns lie within the render distance plus the margin and that have a chunk beyond its vertical
distance; a chunk of such a box is within the reach up to `max(distance, BODY_VERTICAL_REACH)`
(16 chunks: from the sea past the highest islet) up or down, at every render distance, and those
chunks are merged into the sending order (`well_offsets`, deduplicated with the wells'). Every
server reach (broadcast, the chunks asked for, unloading) adds `.bodies(chunks.bodies())`; the
client keeps chunks along x and z only and meshes what it is sent, so it needs no change.

**Light.** The client's sky light would leave the ground under an islet, and its underside, as
dark as a cave. A body casts no shadow: under its lowest cell in a column the sky comes in again
as open sky (`lighting.rs`, `BodyShadows`, both in the loaded chunks above a box and in it).
The server's hostile spawning reads the same (`ticks::sees_sky_past_bodies`), so no hostile
spawns by day under an islet; nothing spawns on an islet or in its field (`spawning::spawn_at`),
and no herd comes back on one (`wildlife::ground`). Rain is not changed: it does not fall under
an islet.

**Small bodies.** Dropped items and arrows fall onto the faces through `body_pull` (current
gravity taken as down, so no sticky edge), with the body's weight; mobs fall along
`body_gravity` as in a crystal's field.

**View over an edge** (`client/src/camera/gravity_turn.rs`, `carry`). `reupright` keeps where the
look points: walking east off the top, the look east became straight up in the frame of the east
face, the sky. When the new gravity is a body's and the old look points out along the new up
(over the edge), the view now turns with the body by the quarter turn from the old up to the
new, the pitch kept, so it goes on down the face; a look toward the new face (falling onto it)
and half turns keep `reupright`. Crystals keep `reupright`.

**Tests**: `bodies::tests` (dominant face, ties and the sticky share, weight full to `h + 1` and
nothing at the reach, cells and lowest cells, same seed same islets, every islet in its region,
clear of spawn and ground, heart inside); `movement::tests` (an east walk over the edge turns to
the east face and never leaves the surface, then stands; a flip out of the field is refused; a
jump on a body rises higher than in the world); `dropped_items` (an item beside a body falls onto
its face); `reach::tests` (a body's chunks over the ground are within and sent once, at every
render distance; far from it nothing changes); `generation::tests` and `islets::tests` (no
islet over the spawn of six seeds, an islet's top generated above the early-return height with
its lit crystal and ore, the sky away from islets empty, decorations in their box, trees on the
top, turf on the faces); `gravity_turn::tests` (carried over an edge, the look goes on along the
new face, from every face to every face).

**Known limits**: a world's sky chunks that a player built in before keep what was saved and cut
the islet there; worldgen mods that build in the sky may meet an islet; rain falls through the
shadow's light but not through the islet; a body on the very edge of its reach weighs almost
nothing (drifting) before the world's gravity takes it back, as the design says.

## As built — lot 3 (Jetpack and magnetic boots)

Built on `feat/space`, 2026-12-10.

**Constants** (`shared/src/players/constants.rs`): `JETPACK_MAX_WEIGHT` 0.6 (raised from 0.5 after lot 3; strictly below it
the jetpack pushes and the boots catch; at it or above, standing, the jetpack fills again),
`JETPACK_THRUST` 15 blocks/s², `JETPACK_FUEL_MS` 30 000, `JETPACK_REFUEL` 6 (full in 5 s),
`MAGNET_REACH` 0.05 block (how near a side a block must be to catch), `MAGNET_GRIP` 1 block (how
far under the feet a block must be to keep holding).

**The moves** (`shared/src/players/space_moves.rs`, called from `movement.rs`). State in
`Footwork`: `jet_spent_ms`, `jet_thrust` (the push of this input, a world direction as long as
the share of full thrust, for the flames and the hiss), `dampeners_off`, `dampeners_key_held`,
`magnetised`, `magnet_catches` (wrapping, for the clank).

- `jetpack`: while `weighs_little` (not flying, weight below `JETPACK_MAX_WEIGHT`), with fuel and
  the move allowed. The walking keys along the camera's forward and right (full 3D: the look's
  pitch counts), jump and sneak along the frame's up and down, normalised, times
  `JETPACK_THRUST × delta`. No key and the dampeners on: the velocity is braked by
  `min(speed, JETPACK_THRUST × delta)` against itself, so it reaches exactly zero and never
  overshoots. Fuel burnt: `ceil(delta_ms × share)`, share 1 for thrust, the braked part of a full
  brake otherwise. It runs in the drifter's branch after the drift, and in the walker's branch of
  a weak field (an islet's fading pull), where its push replaces the walk of that input.
- The dampeners' key is a **held** action (`NetworkAction::ToggleDampeners` in
  `controller::HELD_ACTIONS`), toggled on its rising edge in the simulation
  (`dampeners_key_held`): a one-shot press would have been stripped by the four places that
  spend presses, and an edge in the `Footwork` is predicted and replayed like the rest.
- `refill_jetpack`: on the ground, weight at least `JETPACK_MAX_WEIGHT`, not pushing.
- `magnetise` (after `move_in_frame`): not held, the boots allowed, `weighs_little`, not in a
  liquid. The side is chosen among the current down and the six directions: the box probed
  `MAGNET_REACH` toward it collides, and the velocity does not leave it; the one most along the
  way the body goes wins. The turn is the crystals' (`reanchor_where`, quarter turns keep the
  feet), accepted only if the re-anchored box still grips. Then `magnetised` and the gravity are
  set, and the turn is returned like a crystal's so the client's `gravity_turn` turns the view.
- Held, `weight_at` returns 1: the body walks, jumps and lands as in the world. `regravitate`
  is skipped while held (an islet's or a zone's pull does not turn it away). `keep_hold` (before
  the weight) lets go when flying, in a liquid, where the pull weighs `JETPACK_MAX_WEIGHT` or
  more, or when the rule forbids it; `magnetise` lets go when the body is off the ground and the
  box shifted `MAGNET_GRIP` down collides with nothing (an edge walked off), setting the velocity
  to the walk (`pace`) so that the body drifts on at the pace it walked rather than hovering at
  the edge; a jump (`apply_vertical_velocity` → `jump_off`) lets go with the jump's velocity. A catch
  with the jump key held spends that press (`jump_spent`, the buffer emptied): the boots let go
  only on a new press. Without it, Space held with the jetpack on an islet threw the body to and
  fro between the face and the leaves over it: the boots caught one, the held key jumped off at
  once, the jetpack's up only cancelled the islet's pull (15 blocks/s² against 0.5 × 30), and the
  boots caught the other.

**Prediction.** Everything is in the `MovementState` and derived from the map, the inputs and
the state, the same on both sides; `jet_thrust` is compared within `STATE_EPSILON` with the
velocity it follows (`MovementState::approx_eq`), the flags exactly. A test resumes a held
player from its state and moves it as the server does.

**Rules.** `AccessoryMove::Jetpack` and `Magnetise` (appended), `WorldRules`/`ForbiddenMoves`
`jetpacking` and `magnetising`, the `AIR_MOBILITY` module's moves (`features.rs`), the mod API's
`MOVES` (additive, `docs/MODS.md`; packs rebuilt).

**Items.** `jetpack` (back slot) and `magnetic_boots` (passive), `tools.ron`; recipes
(`crafting.ron`): jetpack `MCM / MKM / C C` (meteoric iron ingot, copper ingot, coal or charcoal),
boots `M M / MLM / I I` (meteoric iron ingot, leather, iron ingot). Textures `Jetpack.png`,
`MagneticBoots.png`. Names, Codex entries, move lines, rule names, key and HUD texts in `en` and
`fr`; a Codex guide `weightlessness` (and the wiki's nav), rows in the accessories guide and
the commands guide.

**Client.** Default key of the dampeners: **`` ` ``** (Backquote): X is Swap hands, and every
letter is taken (a test checks that no two defaults clash). HUD: the jetpack's gauge
(`hud/jetpack_fuel.rs`, `HudGauge::JetpackFuel`) on the feathers' row over the right of the
hotbar, left of the Rocket Boots' gauge when it shows, with the dampeners' word and key; a
weight chip (`hud/weight.rs`) in the top-left column under the effects, hidden at full weight,
else the share in percent, *Weightless*, or *Held by the boots*. Flames from two nozzles on the
back opposite `jet_thrust`, for everyone (`player/air_moves.rs`); the hiss loops for the local
player (`audio/glide.rs`, `Air::Jet`) and comes in bursts from the others; a clank on each
catch. The boots draw on the legs; the jetpack is not drawn on the model.

**Deviations**: built with `JETPACK_MAX_WEIGHT` 0.5, which left the islets' faces (exactly
`STRENGTH`, 0.5) out; raised to 0.6 afterwards so that the jetpack pushes and the boots hold on
the islets too, never in the world (a test ties `STRENGTH` < `JETPACK_MAX_WEIGHT` < 1). The
jetpack refills only where the world weighs (standing at 0.6 or more). The jetpack refills while held to a wall (held, the body weighs 1 and stands).
An edge walked off leaves at the walking pace.

## As built — lot 4 (The Room Without Up)

Built on `feat/space`, 2026-12-10. The pack `games/weightless` (id `weightless`), on the kit;
its pieces are described in `docs/MINIGAMES.md`, "The Room Without Up".

**The map** (`common`, drawn by `worldgen`). A hollow cube of 40 inner cells (x and z −20..19, y
81..120) in a void world: walls one block thick of `light_gray_concrete` panels cut by
`gray_concrete` seams, the west wall `orange_concrete` (Braise) and the east one
`light_blue_concrete` (Givre), a `polished_basalt` frame on the twelve edges, `glowcrystal`
lamps at the crossings of the seams (every wall lit alike), and a `glass` window in the middle
of the bottom wall. Cover floats at least two cells clear of every wall, mirrored across x =
−0.5: two basalt plates before each side wall (out of the line of every start), six copper
crates a side, two basalt bars across the room (y 90 and 112) and a glowcrystal core at the
centre. The waiting gallery stands under the room (floor y 64), out of the zone, so that the
waiting players walk and the spectators look up through the window.

**The zone.** One `Weightless` zone (`worldgen::zones`): centre (0, 0), radius 38, y 72..129,
which holds every cell of the room 8 blocks past its walls, edges and corners (the margin is
Euclidean: the cube's corners are √2 × 20 from the axis), and leaves the gallery out. Its look:
a cool light (`0xD8E4FF`, brightness 10) and a dark blue haze above and below.

**The match.** 2 to 8 players, two teams (the kit's), a locked loadout of `jetpack` and
`magnetic_boots` lent at each arrival and start, a bow, a dagger and 64 arrows (given again
under 16). Each side starts on up to 8 places of its own wall, the feet 0.01 block off it
(inside `MAGNET_REACH`), facing the other wall: the boots catch on the first tick of movement.
First side to 10 hits, or the side ahead after 5 minutes, a tie a draw; the kit's option Match
plays series. Rules on: `pvp`, `jetpacking`, `magnetising`; off: hunger, mobs, drops, fall
damage, day cycle, weather and every other move. Bots are turrets on their wall (a shot every 6
s, aimed where the foe was as the draw began and off it by an angle that changes shot after
shot, `common::bot_aim`; the dagger within 3). Built first with a shot every 4 s, one in five
straight at the foe: in the recette a lone player was frozen 3 to 4 times a minute and a round
ended 10–2 in a minute and a half.

**The freeze.** The engine gives a mod no hit event, so the match reads each fighter's health
every tick (as The Cage does); a loss of 1 or more is a hit. The struck player is frozen for 3 s:
its accessories are locked empty (`lock_accessories(player, &[])`: the jetpack does not push and
`keep_hold` lets the boots go), its inventory is cleared (no shot, no blow), blows are refused
(`set_damage_immune`), its health is held at 20 each tick (arrows hurt through immunity), and it
is launched 4 blocks/s away from the striker. It drifts until the freeze ends, then gets its
loadout and its arms back where it floats. A death (a hit that kills before the next tick) is
counted the same, and the player respawns on its wall.

**Tests.** Native (`games/weightless/mod/common/src/tests.rs`, in `tools/dev/check.sh`): the
room is closed (a flood fill from the centre stays inside), its walls whole and lit, the colours
only on the side walls, the map mirrored, the cover clear of the walls, the zone over the room
and not the gallery, the waiting spawn on the gallery floor, the spawns on opposite walls within
the boots' reach without overlap and each with a clear view across the room, the score, the
throw, the side panel's widths and the bots' aim (most shots wide of a still foe across the room,
more hits nearer, a foe that moved its width since the draw began missed). `server/tests/weightless_pack.rs`: a joined player starts in
the room on its wall, weightless, with the bow, the arrows, the dagger and the locked jetpack
and boots, is held by the boots after a few ticks and drifts off with a jump; a hit freezes (no
accessories, no bow, whole health, a second hit not counted), thaws with the kit back, and hits
play a match to its results.

**Listing.** `hub/network.example.toml` and migration `0041_weightless.sql`, the hub's catalogue
test lists, `NETWORK_MAX_RUNNING` 13 (a lobby and one of each of 12 games); the lobby's
`common::OFF_RING` (no islet yet: `/play weightless` queues for it, the bench opens it); 23
`weightless.*` lang keys in `en` and `fr`; a Codex guide `room-without-up` and its wiki nav entry.
No protocol change.

**Deviations**:

- "Eliminations" are hits: nobody leaves the room, a frozen player is out of the fight for 3 s.
- The striker of a hit is the nearest foe not frozen, since the health tells no killer; two
  shooters at once may be credited the wrong way round.
- A frozen player keeps the base push-off of weightlessness (Jump against a block, along the
  look): the engine has no rule that forbids it alone.
- Bots do not fly: they keep their wall and shoot.
