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

- It pushes only where the weight is below `JETPACK_MAX_WEIGHT` (0.5): never in the world's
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

- Only while drifting or in a weak field (weight below 0.5).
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
