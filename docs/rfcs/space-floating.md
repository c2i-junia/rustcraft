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
