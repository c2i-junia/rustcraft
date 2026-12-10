# Space, wave 2: Rising

Status: ordered 2026-12-10, being built on `feat/space-rise`.

The second wave of the space extension studied in "Franchir la Voûte" (French artifact:
https://claude.ai/artifact/YbJtJqqEpBXv3RQgZ1MBxG), after wave 1, Floating
(`docs/rfcs/space-floating.md`, merged). The owner's decisions D1–D8 of the study still hold:
space is the top of our own world, in the same map; bodies are rounded cubes with six-way
gravity; flight keeps momentum with dampeners; one Pâle, fixed in the sky near the spawn;
asteroids everywhere up there; no portal across the Voûte.

This wave makes space a place one can **go to and see**, in Creative first:

1. **The Voûte** (y 400 to 1 500): the world's weight fades from 1 to 0 as one climbs, the sky
   turns black with stars by day, and the flat world below is drawn as a globe.
2. **The Void** (above y 1 500): weightless, lit from every side, sown with asteroids, the
   **Éboulis**.
3. **La Pâle** (en "the Pale"), a rounded-cube moon of about 384 blocks, 0.4 g, fixed in the sky
   near the spawn, seen from the ground by day and by night, that one can land on and walk
   around.
4. The skeleton of the pack **`space`**, which owns all of it: the engine offers fields, a vault
   and far bodies; the Pâle and the asteroids live in the pack, as the Abyss does.

Air, suits, sealed rooms and rockets are wave 3 (Living); rich asteroids, stations, the comet
and Rouille are wave 4. Survival players cannot reach the Void in this wave (the jetpack does
not push in the world's full weight): it is played in Creative.

## Goals, non-goals, anti-goals

Goals: fly up from one's base in Creative and feel the world fall away (the weight fades, the
sky darkens, stars show at noon, the ground curves into a globe under the clouds); see the Pâle
hanging in the sky from anywhere near the spawn, grow as one flies to it, land on it in its
0.4 g, walk over its edges; drift among asteroids and hold to one with the magnetic boots; come
back down to exactly where one left.

Non-goals: air and suits, rockets, orbits, moving bodies, other Pâles, far impostors of the
asteroids, villages lit on the night globe, mobs of space, a sky that turns with a body's
gravity (the sky keeps the world's +Y, as today).

Anti-goals: a client and a server that disagree on weight anywhere in the Voûte (rubber-banding);
a world where nothing changes below y 400 for a player who never goes up (the ground, the
islets, the clouds, the Abyss, the network's games all stay as they are); a moon that pops in
or shows holes while its chunks load; a frame-rate cost for players on the ground; tests frozen
on today's heights and colours.

## 1. The vault: weight that fades with height

A pack's worldgen may declare a **vault**: `fade_bottom` (400) and `void_bottom` (1 500). The
world's own pull, which was `Pull::WORLD` (down, weight 1) everywhere, becomes a function of
height when the map has a vault: weight 1 up to `fade_bottom`, falling linearly to 0 at
`void_bottom`, and 0 above it. Down stays down. Without a vault (every world without the pack,
every game of the network), nothing changes.

- `ChunkMap` holds the vault beside the bodies and the zones; `select_pull`'s last step asks it
  (`Pull::world_at(vault, y)` or equivalent), and so does every fast path that returned
  `Pull::WORLD` (`crystals::body_pull`, `may_reach`-style shortcuts). A zone's `pull`/`outward`
  keeps weight 1; crystals keep 1; bodies keep theirs.
- Everything that already reads the weight follows: players (drifting above `void_bottom`, the
  jetpack and the boots working above the height where the weight falls under
  `JETPACK_MAX_WEIGHT`), dropped items, arrows, floats, pearls, fall distance (weighted, as wave
  1 did).
- Mobs, TNT, minecarts and mounts keep the world's full weight (known limit: none spawns up
  there).
- The client knows the vault from the server's answer at login (section 4), never from its own
  guess, so both sides compute the same weight.

## 2. Declared bodies and the Pâle

Wave 1's `Bodies` held the islets of the seed and bodies "given one by one". A worldgen pack may
now **declare bodies**: centre (a cell), half size, strength, and a **look** for the far
impostor (the block whose map colour paints it). The engine merges them into `ChunkMap::bodies`
on the server and on the client (sent at login, section 4); their field, their edges, their
re-anchoring and the view over an edge are wave 1's, unchanged. The engine never generates a
declared body's blocks: the pack's `generate` does.

**La Pâle** (pack `space`):

- one rounded cube, half size 192, strength 0.4 (a jump goes 2.5 times as high), field reach
  1.6 × 192 (about 307 blocks), centre at y 4 200, about 800 blocks from the spawn's column, in a
  direction drawn from the seed: from the spawn it hangs high in the sky, not at the zenith;
- its skin: **regolith** (a new block, pale grey and loose, Pixel Perfection's gravel family or
  drawn in its style) a few blocks deep over a pale stone; craters on every face (bowls of
  regolith with a raised rim, a few dozen, sizes from 6 to 40, deterministic from the seed);
  ice in the shadow of the deeper craters' floors; native lit gravity crystals in some crater
  walls; meteoric iron ore inside (wave 1's ore);
- its chunks are generated by the pack's `generate` for its box only; the rest of the region is
  left empty.

**The Éboulis** (en "the Scree"), asteroids, pack `space`:

- in the band y 2 000 to 7 000, everywhere in x and z (the pack's region), one asteroid at most
  per cell of a few dozen blocks, drawn from the seed and the cell, none within the Pâle's field
  plus a margin;
- lumpy rounded rocks (a superellipsoid deformed by a noise), half size about 3 to 14, of stone
  and a darker rock, with some meteoric iron, some iron and copper ore, and ice in some;
- **no field**: they are too small for gravity. One drifts to them and holds with the magnetic
  boots (wave 1), the jetpack works there (weight 0);
- generation must stay cheap: a chunk of the band that meets no asteroid is answered at once.

The pack's **region** covers the vault's band and the Pâle; it never touches chunks below
`fade_bottom`.

## 3. The look of the Voûte and the Void (client)

All of it fades in with the camera's height through the vault, so below `fade_bottom` the client
draws exactly what it draws today, and without a vault nothing changes.

- **The sky turns black.** Bevy's physical sky is scaled for 100 km of air; the Voûte is 1.1 km.
  Between `fade_bottom` and `void_bottom` the sky goes from today's to black (by whatever is
  cleanest: the atmosphere's scale, the altitude it is given, or a blend toward black), the
  environment map and the fog follow, and the same holds with shaders Off (the clear colour).
- **Stars by day**: their visibility rises with height (full above `void_bottom`, sun or not).
  The sun and the moon stay; their fade at the horizon follows the lower horizon one sees from
  up high.
- **The clouds** are seen from above without a visible edge to their disc (they fade with height,
  and the globe carries their look further out).
- **No rain or snow** above the clouds.
- **The globe.** Above the vertical reach of the ground (nothing below is loaded), the ground is
  painted under the player from the seed: each column's colour from its biome's `map_colour`, the
  sea below `SEA_LEVEL`, relief shading from the noise heights (`TerrainSurfaces`: the sky wells'
  surfaces where there are some, so the Abyss shows as a pit). The painted disc is centred under
  the player and moves with it block for block (one comes back down where one is), and it bends
  down away from the player more as one climbs, until above the Void it reads as the top of a
  globe under the feet. It joins the loaded chunks and the horizon skirt without a seam or a gap
  while climbing from the ground. Player builds are not on it (known limit). Its cost on the
  ground is nil (not built, not drawn) and up high bounded (a coarse grid, rebuilt only when the
  player has moved far enough).
- **The light of the Void.** Today sky light only comes down from +Y, and wave 1's
  `BodyShadows` relights what is under a body. Above `void_bottom`, sky light comes from every
  side (the six axes: a cell sees the sky if open space lies along any of them out of the
  chunks it has), so an asteroid does not cast a dark column onto the next one below, and the
  sides and underside of the Pâle are lit as its top is. Caves stay dark.

## 4. The far Pâle (client) and the protocol

**The far impostor.** A declared body is drawn by the client at its true place as a smooth
rounded-cube mesh (the same superellipsoid), coloured from its look block's map colour with a
little variation (its craters may be painted), lit by the sun's direction, with
`NoFrustumCulling` (the camera's culling far plane is 1 000 blocks), from the ground at any
distance. It is **inset** a few blocks under the real surface and drawn with back faces culled:
where the real chunks are loaded they cover it, where they are not it fills the gap, so the moon
never shows holes while it loads, and from inside a crater or a cave one never sees it. The sky
shows through nothing: it hides the stars and the sky behind it (it is not additive like the
sun's quad). By day it is a pale grey shape in the blue; by night it is lit by the sun's
direction like a real moon (its lit faces are those turned to the sun).

**Login.** The vault and the declared bodies reach the client in the login answer, beside the
zones (`AuthRegisterResponse`), so both sides always agree. A protocol change: one file in
`crates/protocol/changes/`.

**Mod API.** The world `worldgen` gains two exports, additions to 0.3.0 by the rule of
`docs/MODS.md` ("Adding to the contract"): `vault() -> option<vault>` and
`bodies() -> list<body>` (asked once at load, after `zones`), with default methods in the SDK,
documented, exercised by a test pack, and every pack rebuilt.

## The pack `space`

`assets/content/space/` (id `space`, en "Space", fr "L'Espace"), `default_enabled = true`,
`features = ["space"]`, capability `worldgen`, its mod in `mod/` built to `worldgen.wasm`: the
vault, the Pâle, the Éboulis, the regolith block, names in every language of `assets/lang/`,
Codex entries. A survival world that already exists gets it too if the features mechanism allows
it without harm (it changes nothing below y 400); else its absence there is noted.

## Protocol and saves

The login answer carries the vault and the declared bodies (protocol file). Nothing new is
saved: the bodies and the vault are asked of the pack at each load. New blocks are data.

## Tests (behaviour, not numbers)

- vault: the weight is full below `fade_bottom`, none above `void_bottom`, and never rises with
  height between them; a player flying up and letting go above the Void drifts; a client resumed
  from the server's state in the Voûte weighs the same; without a vault nothing changes;
- declared bodies: a pack's body pulls a player onto its face and the client and the server know
  the same bodies; a Creative flyer that stops flying in the Pâle's field falls onto the face
  under it; an edge walk on the Pâle turns the body;
- pack: the same seed gives the same Pâle and the same asteroids; no asteroid within the Pâle's
  field; nothing generated below `fade_bottom`; a chunk of the band far from any asteroid is
  empty; the Pâle's heart is solid and its surface is regolith;
- client: below `fade_bottom` the sky, the clouds and the light are today's; the globe is not
  built on the ground; the impostor is hidden where nothing is declared; the Void's light of a
  cell open along a side axis is full;
- pictures (`e2e::places`, looked at, never compared): the ground from y 600, 1 200 and 3 000;
  the Pâle from the spawn by day and by night; the Pâle on approach while it loads; standing on
  its top and on a side face; asteroids in the Void.

## Lots

1. **Vault and declared bodies** (engine): the WIT exports and their SDK defaults, the server
   asking them, `ChunkMap`'s vault, the weight by height in `select_pull` and its fast paths, the
   bodies merged, the login answer and the client setting both, the protocol file, a test pack,
   `just docs`.
2. **The pack `space`**: the Pâle and the Éboulis generated, the regolith, the pack's manifest
   and region, lang, Codex entries, pictures standing on the Pâle and among asteroids.
3. **The look of the Voûte** (client): the black sky, stars by day, clouds from above, no rain up
   there, the globe, the light of the Void.
4. **The far Pâle and polish**: the impostor, pictures from the ground and on approach, a Codex
   guide to the Voûte, the changelog fragment, this document's "As built", play build.

Lots 2 and 3 only need lot 1, and touch different crates; lot 4 needs both.
