# The Abyss, first layer: the life of the precipice

Spec of the first slice of the third Abyss vision, "L'Abîme habité": the plants, blocks and
creatures of the first layer (the Rim, from the lip down to the Veil). It builds on the shape of
`docs/rfcs/abyss-rim-v2.md`, which it does not change. Checked against `main` 45743b07. The
vision is the artifact
https://claude.ai/artifact/RotwjiRQ91qwUZzHkvTdbu (renders of voxel models placed on the
prototype of the second vision; its scripts are in `tools/assetgen/abyss_life/`).

## Intent

The precipice is majestic but empty. The vision fills it with life that has a place, an hour
and a use: wyverns that nest on the needles and ride the air over the void, swifts that skim
the wall, glowing parasols that rise out of the Veil at night, fungus brackets that make a
staircase down the wall, trees leaning over the drop, a giant tree whose fruit glows. Every
piece answers one question: how to go down the precipice, and come back up.

## Goals

- From the lip by day: wyverns circling over the needles, two by two around their nests, la
  Vieille (the matriarch, larger, mossy) over le Doigt; swifts in loops along the wall; leaning
  trees at the edge; white plumes on the ledges; lines of fungus brackets down the wall.
- At dusk, every wyvern of the shaft flies one ring around le Doigt, then goes to its nest.
- At night, parasols rise by dozens out of the Veil, glowing, and sink back at dawn; the
  brackets' gills glow faintly, so each staircase shows as a dotted line down the wall.
- The descent: a bracket cancels the fall of whoever lands on it; cliff beard hanging under the
  brackets can be climbed to catch oneself.
- Danger is falling, not damage: a wyvern that dives at an intruder near its nest pushes hard
  and hurts little. Taking an egg sends la Vieille after the thief until dusk.
- The engine gains only generic pieces, none naming the Abyss.

## Non-goals (later slices of the vision, in its order)

The Grimpe-strate (needs a third body, a clinger), gliding (the canvas wing and the thermals),
the Ermite (trades for a pack mob, the Nacelle), the Lanterniers (moving lights, glyph bridges),
the giants (the Fendeur, the Dériveur; they need mobs drawn beyond 12 chunks), the young wyvern
and the mount. The client's decorative flocks of the Veil stay as they are (they show far
birds; the swifts are near ones).

## Decisions

The owner asked to start implementing without answering the vision's four questions; the
vision's proposals are taken:

| Question | Answer |
|---|---|
| Wyverns dangerous? | Territorial: they dive only near their nests and over the broken arch's deck |
| The canvas wing outside the Abyss | Everywhere (later slice) |
| The Dériveur's back | Spectacle first, its back later (later slice) |
| The Fendeur catches the fallen | Yes, once trusted (later slice) |

## Time

The server's tick is the world's clock (`world::now()`): `t = now % 24000`; night is `t <
12000` (it starts at sunset, as `shared::world::hostiles::is_night`), dawn at `t = 12000`, noon
at 18000. Dusk is `t >= 21600` (the last two minutes of the day).

## Engine pieces

### Cushioning blocks (content, `shared`)

A block may declare `cushion: true`. A player who lands on such a block (the block under the
feet when the fall ends) takes no fall damage, whatever the height, as in water. Default false.
Generic; documented in `docs/reference/content-format.md`.

### Climbable blocks (content, `shared`)

A block may declare `climb: true`: it is climbed as a ladder (the rule of
`shared/src/players/movement.rs::climb`: slow fall, climb by jumping or walking against it,
hold on by sneaking, fall distance reset). The ladder's own entry gets `climb: true`, and the
code stops naming `BlockId::Ladder` there. Default false.

### Flight attitude (client)

A pack kind with `body: Flyer` is drawn pitched along its climb or dive and banked into its
turns: from its smoothed velocity `v` and yaw rate `ω` (rad/s), pitch `atan2(v.y, max(|v.xz|, 4))`
(the floor of 4 b/s keeps a slow drifter, a parasol rising at 1 b/s, nearly level) and roll
`-0.35 ω`, each clamped to ±0.6 rad and eased over about 0.25 s; still, both go back to 0. It
turns the model, not the mob's box. The engine's own flyers are unchanged.

### Nothing else

Mobs, intents, `spawn`, `remove`, `count`, `players::nearest`, `players::mode`, block events and
`now()` exist (mod API 0.3.0 unchanged, no protocol bump unless the content fields need one:
the content is sent to clients, so `PROTOCOL_ID` moves by one if the block fields travel).
Mobs are sent to clients within 12 chunks, so a wyvern is seen up to 192 blocks away.

## New pack content (`abyss.ron`)

Names in English and French; textures from Pixel Perfection first (CLAUDE.md), else drawn by
`tools/assetgen/abyss_textures.py` (16x16, fixed seeds).

| Name | Kind | Notes |
|---|---|---|
| `abyss_bracket` | block | Bracket fungus (fr "Amadouvier"): a full cube, `cushion: true`, light 5 (its gills), tools Axe, faces top (cap), bottom (glowing gills), sides (rim) |
| `abyss_cliff_beard` | block | Cliff beard (fr "Barbe-de-falaise"): like `cave_vine` (`Flora`, `hangs`, `sway: Whole`, no collision), `climb: true`, grey-green |
| `abyss_plume` | block | Windplume (fr "Aigrette"): like `tall_grass`, white plumes, `sway: Top` |
| `abyss_leaning_log`, `abyss_leaning_leaves`, `abyss_leaning_planks` | blocks | The leaning tree (fr "Penchant"): pale silver bark, dark red-brown heart; leaves like `oak_leaves`, `tint: None`, silver-green; planks like `oak_planks`; recipe one log -> 4 planks; the log smelts to charcoal and burns 300 ticks, like the game's logs |
| `abyss_lantern_fruit_pod` | block | Lantern fruit pod (fr "Gousse de lampe-fruit"), a lantern fruit hanging under a giant's crown: `Flora`, `hangs`, light 13, no collision, drops `abyss_lantern_fruit` |
| `abyss_lantern_fruit` | item | Lantern fruit (fr "Lampe-fruit"): food `(4, 6.0)` |
| `abyss_nest` | block | Woven nest (fr "Nid tressé"): like `hay_block` if the content has one, else a solid of break 4, tools Axe |
| `abyss_wyvern_egg` | block | Wyvern egg (fr "Œuf de vouivre"): `Box`-shaped if the shapes allow, else `Flora`, drops itself |
| `abyss_wyvern_scale` | item | Wyvern scale (fr "Écaille de vouivre"), material |
| `abyss_parasol_silk` | item | Parasol silk (fr "Soie d'ombrelle"), material |

### Mobs

| Name | en / fr | Body | Health | Box | Speed | Strike | Drops |
|---|---|---|---|---|---|---|---|
| `abyss_wyvern` | Strata Wyvern / Vouivre des strates | Flyer | 30 | (2.4, 1.4, 2.4) | 8.0 | damage 2, reach 2.5, cooldown 40, knock_back 1.6 | scale `Range(1, 2)` |
| `abyss_matriarch` | The Old One / La Vieille | Flyer | 90 | (3.2, 1.8, 3.2) | 7.0 | damage 4, reach 3.5, cooldown 40, knock_back 2.2 | scale `Range(4, 6)` |
| `abyss_swift` | Rock Swift / Pique-roc | Flyer | 2 | (0.5, 0.3, 0.5) | 10.0 | none | none |
| `abyss_parasol` | Parasol / Ombrelle | Flyer | 4 | (1.2, 1.2, 1.2) | 1.2 | none | silk `Range(1, 2)` |

Their models are voxel `.glb` files (`assets/models/animated/AbyssWyvern.glb`, `AbyssMatriarch`,
`AbyssSwift`, `AbyssParasol`), built by `tools/assetgen/generate_abyss_creatures.py` with the parts,
palettes and exporter of `tools/assetgen/generate_hostiles.py`, at a voxel size of their own, from the
vision's designs (`tools/assetgen/abyss_life/creatures.py`: `vouivre`, `vouivre(old=True)`,
`piqueroc`, `ombrelle`). One unit is one block. Clips `[Attack, Idle, Walk]`:

| Model | Size | Walk (moving) | Idle (still) | Attack |
|---|---|---|---|---|
| Wyvern | wingspan about 13 | glide: wings held out, slow undulation, a beat every 2 s, tail sway | perched: wings folded, head turns | dive: wings swept back, claws forward |
| Matriarch | wingspan about 19, moss on the back, a torn wing | as the wyvern, slower | as the wyvern | as the wyvern |
| Swift | wingspan about 0.9 | fast beats | wings folded | fast beats |
| Parasol | bell about 2.4 across, tentacles 3 long | the bell pulses, tentacles trail | slower pulse | pulse |

The wyverns' backs take the cliff's banded colours; the parasol's bell and the swift's throat
glow (`*` colours). Each kind has `cry1`, `cry2` and `hurt` sounds in `assets/sounds/mob/<name>/`,
made by a script, as the bestiary's.

## The shape gains (worldgen, `common`)

All random numbers are hashes of the site (`draw`, `mix`), never a clock.

### Bracket staircases

6 staircases at angles drawn from the site, 0.5 rad apart at least, 0.15 rad from a river's
curtain and from the Vire's start at least. Each is a run of shelves from `y = LIP_REF - 6`
down to `VEIL_TOP + 3`: each next shelf 4 to 8 lower and shifted along the wall by 1.5 to 4
blocks, alternately to either side. A shelf is one block thick at its `y`: the air cells within
`ρ` (2 to 3.5; the first 3.5) of the wall's point `(Rw(θ, y), θ)` horizontally; it rests on
the wall. Under each shelf, from a third of its outer cells, cliff beard hangs 3 to 9 long,
straight down while in air.

### Plumes

On ledges of the wall above the Veil (an air cell over the wall's moss, `Face(Moss)`), one cell
in 10; on the needles' top grass, one in 12; on the ground within 6 of the outline, one in 8.

### Leaning trees

12 at the lip, at angles drawn 0.3 rad apart at least, 0.1 rad from a river, a Borne and the
Vire's start. The root is on the ground at `r = R0(θ) + 2`; the trunk leans toward the centre
at 35 to 55 degrees from the vertical, 9 to 15 long, a line of logs (2 by 2 for its first 3
blocks); the crown, at its tip, an ellipsoid of leaves of radius 3.5 to 5 across and 2.5 high.

### Lantern fruits

Under the crown of each giant tree (le Doigt's and the pool needle's): one column of the crown
in 9 gets a pod in the air cell under its lowest leaf.

### Nests

A nest on le Doigt (la Vieille's) and on each other needle whose top is at least 20 over the
Veil's top, up to 5 of them, the highest first. A nest is a ring of `abyss_nest`, outer radius
3, inner 1.5, 2 high, on the top's grass, at the point of the top farthest from its tree and
its pool that keeps the ring on grass; 1 to 3 eggs (`abyss_wyvern_egg`) on its floor.
`common::nests(&Shape) -> Vec<Nest>`, `Nest { x, y, z, matriarch: bool }` (the centre cell of
the floor), is shared by the worldgen and the gameplay.

## The life (gameplay, `gameplay.wasm`)

The behaviours are pure functions in `common::life` (plain types, native tests); the gameplay
mod builds the `Shape` in `init`, as the worldgen does, maps views and intents, and registers
`think` for the four kinds, `every(20)` for the populations and `on_blocks` for the eggs. What
it remembers of each mob (its nest or colony, its state, its timers) is keyed by its id and
saved with the mod's state.

### Swifts

8 colonies on the wall, at angles drawn from the site (0.15 rad from a curtain), `y` in [10,
60], at the wall's point. A colony keeps 7 swifts within 40 blocks while a player is within 96
(spawned 3 blocks out from the wall, at most 2 a second). By day each swift flies loops in
front of its colony: an ellipse along the wall 20 to 50 long, 6 to 20 out, ±12 in height, each
swift at its own phase, the next point a quarter-second ahead with a jitter of 1.5; where the
wall above or below juts out, the loop comes in nearer it, within 39 blocks of the colony's
point, so that the colony counts its swifts. At night
they go to the colony's point and stand.

### Parasols

At night, for each player inside the shaft above the Veil (`band == Rim` and `r < R0`): while
fewer than 30 parasols are within 96 of the player, one appears every second at `y = VEIL_TOP +
1` in an air column 24 to 80 from the player horizontally, at least 12 from the wall. Each rises
at its speed toward a height drawn in [10, 85], drifting sideways by up to 0.3 a second; there
it bobs, ±2. By day each sinks straight down; one under `VEIL_TOP - 3`, or still out after 60 s
of day, is removed. A parasol more than 160 from every player is removed.

### Wyverns

Each nest keeps 2 (le Doigt's: la Vieille and one wyvern) while a player is within 160 of it,
spawned 2 over its floor; never more wyverns of a kind in the shaft than its nests ask for
(`mobs::count` over the shaft). A wyvern with no memory (a lost state) is given to the nest of
its kind with the fewest. One that died is replaced the next dawn.

| State | When | What it does |
|---|---|---|
| Soar | by day | circles a thermal over the void beside its nest's needle: centre 25 toward the shaft's centre from the nest, radius 18 to 40 changing slowly, height from its nest's `y - 10` to `y + 50`, a period of about 90 s, its own direction; flies to the point 20 degrees ahead. La Vieille: radius 40 to 70, height 100 to 140 |
| Roost | every 3 to 5 minutes of soaring, for 40 to 90 s; all night | flies to 1.5 over its nest's floor, stands there |
| Ring | dusk (`t >= 21600`) | every wyvern circles le Doigt at radius 50, `y = DOIGT_TOP + 15`, the same way round, spread by its index; at night they roost |
| Guard | a player in survival or adventure within 20 horizontally and 16 vertically of its nest, or on the arch's deck (the arch's plan, deck at 50), not at night | `Attack` the player for 4 s, then climb away (25 up, 20 away from the player) for 8 s, again while the player stays |
| Defend | its health went down | `Attack` the nearest player within 24 for 6 s, by day or night |
| Wrath | an egg broken by a player (`block_broken`) | la Vieille, and every wyvern within 64 of that nest, `Attack` the breaker until dusk, its death or its leaving |

## Proof

Native tests for the shape and the behaviours; tests of the pack in the server's harness
(`server/tests/abyss_pack.rs`) for the generated blocks and the populations; the views of the
vision taken in the game with `e2e::places` (le Doigt by day with its wyverns, a staircase from
the lip, the shaft at night with the parasols).

## Compatibility

The new block fields are content: a world keeps its blocks. `PROTOCOL_ID` moves by one if the
fields travel to the client. A world generated before keeps its chunks; new chunks gain the
flora (a seam, as for any worldgen change before release). The mod's state gains its
creatures' memory: an older state does not decode and is dropped (the titles shown are shown
again once).

## What the views showed

The views of `e2e::places` (`assets/content/abyss/mod/places.txt`, its `life_*` shots: seed 42, on
the real GPU, each stand in the shaft and waiting for its creatures with `wait`; dusk and night
stands start their world at their hour, so that the server's clock is at it too) were taken and
looked at against the vision's renders.

What works:

- By day, la Vieille soars high over le Doigt and the wyverns circle over their needles, banked
  and pitched as they turn; seen from the south lip, the arch's deck and over the shaft, at
  their distances they read as wyverns, neither specks nor giants. They show in the older `hero`
  and `needles` views too.
- At dusk the wyverns ring le Doigt at its crown's height; from over the lip it reads as a ring.
- At night the parasols, pale blue with their amber rim, stand out against the dark wall, a dozen
  or more in a view; the brackets' gills make each staircase a dotted line of light down the wall,
  as the goal asks.
- From the void side a staircase reads as a line of shelves down the wall with beard under each;
  from over the lip its upper shelves step down below the edge. Plumes show as white tufts on the
  ledges, lantern fruits hang under le Doigt's crown, la Vieille's nest holds its egg.
- Swifts fly along the wall in front of their colonies.

What the views made us fix:

- No wyvern appeared: a nest marked its day when it asked for its wyverns, though the host
  refused them while the chunks over the needles were not loaded yet, which is the case for a
  player who just came; the nest now calls again at the next look (`wyverns::spawns` names each
  point's nest, the gameplay puts its day back when the spawn is refused).
- The leaning trees' trunks read as stacked stone: the bark is now the oak's grain turned silver.
- `places` gained `wait` and stands that start at their hour.

What is left for later slices:

- Swifts, 0.9 across as the spec has them, are small dark birds at 30 blocks and specks from the
  lip: right for swifts, but the loops are hard to see. The vision's flocks would carry better.
- The ring's wyverns take their place on it from a hash of their id, not from their index, so two
  may fly close together; the ring still reads as one.
- The dusk sky of the game is a heavy brown haze (the game's, not the pack's), which flattens the
  ring's view.
- The flyers' tilt pivots about the bottom of their box (up to 0.4 block of drift at full pitch):
  not visible at the distances wyverns are seen from; left as is.
- From over the lip only the upper shelves of a staircase show, the wall bulging under them; the
  caps, red-brown, read on the pale bands better than on the dark top one.
- Not seen yet in a view: a wyvern guarding its nest against a player in survival, la Vieille's
  wrath, a fall caught by a bracket or the beard (the server's tests cover them).
