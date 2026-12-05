# The Abyss under the Veil: the Green Deep

Spec of the redesign of the Abyss under the Veil (y -90 to -256), the part Act I called the
Hanging Woods. Checked against `main` 1b2c51d5. The vision the owner approved ("ta proposition
est superbe, implémente ça", 2026-12-04) is the artifact
https://claude.ai/artifact/L9asz7AyhkBmKxYxEB6rTx, "Les Profondeurs vertes": renders of a voxel
prototype whose scripts stayed in a session scratchpad. This spec turns its synthesis, "le Jardin
des Profondeurs", into worldgen.

## Intent

Under the Veil the shaft reads as unfinished: twelve flat wedge ledges of sand-coloured rootstone
float against the wall with nothing carrying them, 3-wide root bridges cross hundreds of blocks
of void, nothing from above (needles, rivers, the rim's trees) carries on below the clouds, and
the floor is a 4-deep lake that, seen from above, is a blue disc. The depths must instead be a
vertical garden: grand, green, majestic.

## The five rules

1. Everything is carried: no slab in the void. A mass rests on a needle, a root, an island or
   the wall, and the eye sees what holds it.
2. What is above comes down: needles carry on as forested pillars, rivers fall into basins, the
   rim's trees send roots through the Veil.
3. One hero per view: a few forms 30 to 60 blocks across, not fifty small ones.
4. The floor is alive: a forest-lagoon, not a pond.
5. No flat surface over 20 blocks in the void, no fixed spacing, no fixed angle.

## Decisions taken with the owner

The artifact asked four questions; the owner's go took them as proposed.

| Question | Answer |
|---|---|
| Direction | The synthesis: needles' gardens + root bridges + basins + forest-lagoon |
| The floor | A forest-lagoon replaces the lake |
| Amber and cyan glows on the roots | Kept |
| The light lot (Veil shadows, rays) | Yes, as lot 7, on the raymarched Veil now on main |
| Polish | A last lot of rounds on real in-game captures, until the game matches the vision |

## Goals

- Seen from y -110 across the shaft: forested needles rising into the clouds, roots wrapping
  them and leaping from one to the next, basins stepping down under the three rivers, and a
  canopy with lagoons far below.
- Seen straight down from the Veil's underside: a canopy, lagoons and a plunge pool, not a disc
  of water.
- A player can go down without flying: basin to basin (their pools break falls), along the
  roots, from terrace to terrace.
- The centre (r < `VOID_RADIUS` = 90) stays clear of anything new above the floor, and ends in a
  plunge pool at least 4 deep: a dive from the rim is still survivable.
- The worldgen stays within its budgets (`filling_a_thousand_region_chunks_takes_under_two_seconds`
  and the wall's), and every cell stays a pure function of the shape and `(x, y, z)`.

## Non-goals

- New creatures, Rappel, seals; the bands below y -256.
- The band's title ("Hanging Woods") is unchanged.

## What goes

- The ledges, their root bridges and the hanging forest under them (`ledge_cell`, the bridges,
  `flora`). The ledges' plan stays as the anchor of the galleries (see Cradles).
- The rootstone floor at y -256 and the lake from -255 to -252 (`woods.rs`), replaced by the
  Lagoon.
- The rivers' curtains below the first basin.

## The shape

All heights absolute; `r`, `θ` from the site's centre column. Every random number is a hash of
the site (`draw`, `mix`), never of a clock. `Rw(θ, y)` is the wall's radius (`wall_radius`).
`V(x, z; s)` is the 2D value noise of `noise.rs` with lattice spacing `s`, in [-1, 1].

### 1. The Lagoon (the floor)

- Ground height `G(x, z) = -251 + round(4 n) + T`, `n = 0.65 V(x, z; 56) + 0.35 V(x, z; 19)`,
  talus `T = round(14 t²)`, `t = clamp((r - (Rw(θ, -245) - 45)) / 45, 0, 1)`.
- Channels: where `n < 0`, `G = min(G, -253 + round(3 n))`.
- The plunge pool: where `r < 42 + 6 N(θ; 7)`, `G = -256`.
- `G` is clamped to `[-256, -232]`. Cells at `y <= G`: the top one grass (moss where
  `V(x, z; 9) > 0.45`), 3 of dirt under it, rootstone below. `G < y <= WATER_TOP = -252`: water.
  Water touches air only through its top: every water cell's four horizontal neighbours and the
  cell under it are water or solid (a test checks it over the whole floor).
- Ground cover on dry grass: tall grass (1 in 4), fern (1 in 7), glowcap (1 in 90, only within 6
  of water), reeds on the grass cells next to water (1 in 3).
- Floor trees, planned in `Shape::new` as planted spans (`leaning::Planted`): candidates on a
  jittered grid of spacing 8 over dry ground (`G >= WATER_TOP + 1`), out of the plunge pool,
  `r < Rw - 10`, 6 from any needle's skin and island, trunks 4 apart. 300 to 500 per site, their
  crowns meeting in a canopy. Three kinds by hash: jungle (jungle log, jungle leaves; trunk 13
  to 26, crown radius 6 to 8.5, 40 %; one in four an emergent, 10 taller and 2.5 wider), broad
  oak (oak log, oak leaves or, one in two, the olive `abyss_hanging_leaves`; trunk 6 to 15,
  crown 5 to 7, flattened 0.7, 50 %), flowering (oak log, `abyss_blossom`; trunk 6 to 11, crown
  4 to 6, 10 %) (lot 8, round 4: smaller, rounder crowns at more varied heights, so that each
  reads as its own dome). Crowns are 9 to 14 lumps (ellipsoids) jittered around the trunk's top,
  the first 0.7 of the crown on it, the others within 0.42 of it and the lower the farther out
  (a dome), each cell kept by a hash 1 in 7 missing at the rim (ragged). A trunk over 16 is 2
  by 2. Lianas hang under crowns (1 in 6 cells, 3 to 12 long).

### 2. Cradles at the galleries' mouths

Each gallery keeps its winding tunnel and amber chamber. Where its ledge used to be, a cradle
holds its mouth: a bowl of roots and soil hugging the wall, its top 1 under the mouth's floor,
half-ellipse 7 to 10 along the wall and 6 to 9 out, depth 6 at the wall tapering to 1, a rim of
`abyss_root` 1 high, grass on top, one small tree or a glowcap patch, lianas under it.

### 3. The needles' gardens

The needles already stand from the floor up through the Veil. Under `VEIL_BOTTOM`:

- Terraces: each needle with a top above the Veil gets 2 to 4 terrace arcs at heights drawn in
  `[-235, -105]`, 25 apart at least; an arc spans 1.5 to 3.5 rad around the needle (start angle
  drawn), reaches 6 to 12 out of the needle's skin (narrowing to 0 over the arc's last fifth at
  either end), is 4 thick at the skin tapering to 1 at its edge, of the needle's bed stone, with
  grass and 2 of dirt on top. Analytic: a column already holding the needle's hit checks its
  terraces. On each terrace, small trees (needles' `SmallTree`, and broad oaks of half the floor's
  size) 1 per ~25 top cells, ferns, lianas under the edge.
- The skin of every needle under the Veil is mossed more: moss patches where `V > -0.45`
  (instead of the cap's `MOSS_PATCH`), lianas under its undersides 1 in 4.
- The wall under the Veil is green: its skin is moss where `V > -0.6` (rising to the patches'
  threshold over the Veil's lowest 25 rows, which show under its clouds), the beds' stone showing
  through the rest, and lianas hang from 1 in 2 of its undersides, up to 30 long.
- Cliff trees: up to 150 trees grow out of the wall at heights in `[-232, -100]`, drawn by
  rejection: a trunk of oak logs 3 to 6 out of the face, rising a block over its second half,
  then 3 to 7 up to a crown of the floor's kinds (broad oak, or jungle 1 in 3), radius 3.5 to
  5.5, its top 3 under the Veil; their elbows 12 apart (across and up), clear of the needles
  and their terraces, the curtains, the basins, the roots and the cradles.
- Islands: 5 stumps rising from the floor and stopping under the Veil, tops drawn in `[-205,
  -125]`, base radius 9 to 14 (+ the needles' skirt at the foot), same radius law and beds as a
  needle with a rounded top of 5 rows, crowned with grass, 3 of dirt, and 2 to 4 trees. Placed
  like the needles (rejection over the site's draws): `r` in `[100, Rw - 30]`, 24 from any
  needle's skin and from each other, out of each basin stair's box.

### 4. The Basins (vasques)

Under each river's curtain, a stair of 8 travertine basins from y -98 down to the Lagoon.

- The curtain ends at the first basin's water (y -98); above it, nothing changes.
- Tier `i` (0 to 7): water top `y_i = -98 - i h`, `h = (98 + G_wall - 4) / 7` jittered ±15 %,
  `G_wall` the Lagoon's ground at the wall under the curtain. Its centre is on the wall line
  (`Rw(θ_i, y_i) - 1`) at `θ_i` = the curtain's angle shifted sideways by
  `0.55 a_{i-1}` alternately left and right (so the notch of tier `i - 1` falls into tier `i`).
- Its plan is a half-ellipse out of the wall: `a_i = 15 * 1.2^i` along the wall (at most 60),
  `b_i = 11 * 1.2^i` out (at most 46). With `u`, `v` the column's coordinates along and out of
  the wall, `e = (u / a)² + (max(v, 0) / b)²`:
  - shell of `abyss_travertine` where `e <= 1` and
    `y_i - depth sqrt(1 - e)^0.7 - 2 - drip <= y <= y_i + 1`, `depth = max(6, 0.55 b)`,
    drips only in a few clusters (where `V(x, z; 9) > 0.3`), under one column of them in 2,
    `drip = 1 + 9 h² k` (h a hash of the column in [0, 1), k how far into the cluster, 1 at 0.35
    over its edge), only where `e < 0.95`, stopping over the ground or the Lagoon's water (lot 8,
    round 4: under one column in 5 everywhere, they made a comb);
  - water where `e_in <= 1` (radii `a - 2.5`, `b - 2.5`) and `y_i - depth + 3 < y <= y_i`;
  - the lip is the shell's row `y_i + 1`; a notch 5 wide in it at `u = ±0.3 a` (the side the
    next tier lies), whose cells are cascade, not water.
- A cascade sheet falls from each notch to the next tier's water: 3 thick, `2.5 + 0.5 i` half
  wide, widening 1.2 % a row; a foam of cascade 1 to 2 rows over the water where it lands. The
  last tier spills into the Lagoon (its sheet ends on the ground or the water).
- From tier 2, a side basin on either side (each by hash, 3 in 4): 3 rows higher, radii 0.5 to
  0.75 of the tier's, 1.3 to 1.7 `a` sideways, its own notch and sheet down into the tier under.
- Lips are moss in patches (`V(x, z; 6) > -0.35`), with tall grass on 1 in 5 of the mossy
  cells, lianas under the shell of 1 in 3 mossy columns where `e > 0.7` out of the drips'
  clusters (3 to 12 long, stopping over what is under them), and flowering trees (1 per 3
  tiers, planted spans).
- Analytic per basin (a column finds the basins whose box holds it), sheets included; trees
  planted.

### 5. The Roots

All planted in `Shape::new` as spans of `abyss_root`, by stamping balls along paths (cubic
Béziers sampled every `max(0.5, 0.35 radius)` blocks); spans of a column merged. Balls thicker
than 1.8 hold a heartwood of jungle log 1.2 in from their bark, so that the root's lattice
shows wood, not the void behind it. Their top cells under air become moss in patches (where
`V(x + 0.6 y, z; 7) > 0.05`); amber nodules (`abyss_amber`, balls of radius 0.8 to 1.3) sit in
seams of their bark (their centre 0.9 under the skin, on the sides of the wrapping roots), 1 per
45 blocks of path; glowcaps on their top cells 1 in 120. They go on through the trees' crowns.

- Wrapping roots: on each needle whose top is above the Veil, 2 to 3 roots spiral down its skin
  from `VEIL_BOTTOM` to the Lagoon, 1.5 to 3 turns, at the needle's radius + 1.5, thickness 3.5
  tapering to 2.5.
- Root bridges: 5 between pairs of needles whose tops are above the Veil, chosen from the pairs
  40 to 220 apart whose chord keeps 90 from the centre's axis (nearest pairs first, no needle in
  more than 2). Ends on the needles' skins at heights drawn in `[-115, -95]`; the path sags 20 to
  60 (deeper for longer chords). Main strand radius 7 at the ends to 5.5 in the middle, 3 braided
  strands of 0.25 to 0.35 its radius at 2 to 5 turns. A bridge sagging over 30 holds a cradle (as
  in 2, 13 to 17 by 11 to 15) at its lowest point, with a tree. Under a bridge, a hanging root
  under 1 in 6 of its bottom cells (3 to 12 long) and a liana under 1 in 5 of the others (6 to
  28 long).
- Aerial roots: 2 hanging from the Veil's underside (y -91) straight to the Lagoon, radius 2 to
  3, at `r` in `[100, 170]`, 20 from any needle, island or basin.

### 6. The new blocks (pack data)

- `abyss_travertine` (Travertine / Travertin): like stone, texture `calcite.png` of Pixel
  Perfection (`AbyssTravertine.png`).
- `abyss_glowcap` (Glowcap / Luisette): like `mushroom` (cross sprite, no collision), light 7, a
  cyan recolour of `Mushroom.png` (`AbyssGlowcap.png`).
- `abyss_blossom` (Deep Blossom / Fleurs des profondeurs, lot 8): like `oak_leaves`, dropping
  nothing, texture `cherry_leaves.png` of Pixel Perfection (`AbyssBlossom.png`). The travertine
  is warmed to a cream (lot 8), paled halfway back to the calcite once the light under the Veil
  is warm (lot 8, round 4).

New `Material` variants `Travertine`, `Glowcap`, `Reed`, `TallGrass`, `Fern`, `Blossom`
mapped in the worldgen's palette; `Column::surface` treats the plants and leaves as not hiding
the sky.

## Budgets and tests

- `filling_a_thousand_region_chunks_takes_under_two_seconds` and the wall's budget hold.
- `Shape::new` for a site stays under 400 ms natively (it runs once per world in the worldgen
  instance and in the gameplay's `for_life` init, `the_gameplay_init_takes_under_400_ms`); what
  the creatures do not need (floor trees, roots, basins' trees) is planned only when `whole`.
- Tests per module: the Lagoon's water rule, the plunge pool's depth, nothing new within r < 90
  above the floor, terraces and islands carried (every solid cell of them has a solid cell under
  it or beside it toward the needle), basins hold their water (the water rule again), sheets join
  each notch to the next tier, roots' spans merged and deterministic, no cell of the engine kept
  within `LIQUID_MARGIN` of the shaft's air (the existing test still passes).
- `server/tests/abyss_pack.rs`: the shaft is open from the sky to the plunge pool; the rest
  passes.
- `places.txt`: the two Hanging Woods shots are replaced by four of the Green Deep (across from
  y -110, straight down from y -100, a basin stair, a root bridge), checked by eye.

## Lots

1. Blocks: the two new blocks, their textures, the `Material` variants and palette entries.
   Status: done (1de01353).
2. The Lagoon: the floor, plunge pool, ground cover, floor trees; the ledges, bridges and hanging
   forest go; the cradles at the galleries' mouths. Status: done (c379be05).
3. The needles' gardens: terraces, more moss, islands. Status: done (1f921b94).
4. The Basins, and the curtains ending at them. Status: done (0ad2aff2).
5. The Roots: wrapping roots, root bridges with cradles, aerial roots, amber, glowcaps.
   Status: done (01ab3217).
6. Views and finish: `places.txt`, the `preview` and `plan` examples, `abyss_pack.rs`, the pack's
   header comment, `CHANGELOG.txt`, `just check`. Status: done; `Shape::new` planned a third
   faster, the same cells.
7. Light under the Veil (engine, client): the Veil's coverage shades what lies under it. Chunks
   under a Veil sample its coverage along the sun's direction to the Veil's bottom: lit patches
   under its gaps, a dimmer light elsewhere (never black: the sky still lights the depths
   through the cloud). The fog under the Veil scatters light in the gaps' shafts (rays) when the
   sun is up. Generic: it reads the veils a worldgen declares, names no Abyss. Driven by the
   world clock, cheap (budget measured on the real GPU with the e2e bench), off with the shaders
   preset Off. Status: done; how it is drawn in `docs/design/living-veil.md`.
8. Polish: rounds of real captures (`e2e::places` at the vision's views: across from y -110,
   straight down, a basin stair, a root bridge, the Lagoon from a terrace, at noon and in the
   evening), each compared with the artifact's renders and fixed (shapes, densities, colours,
   light) until the game looks as good as the vision. The final captures go beside the concept
   art. Status: done; four rounds. The Lagoon's trees on a grid of 8 make a canopy, with
   emergents and a pink `abyss_blossom`; the wall under the Veil mossed, hung with long lianas
   and grown with cliff trees; the roots' heartwood under their bark, their moss in patches,
   their amber small and rare in seams; the travertine cream, its lips mossed, its drips sparse;
   the terraces' trees doubled; `places.txt` gains the views from over the forest, the bridge's
   side, the synthesis and the canopy (noon and evening), its world kept clear. `Shape::new` 234
   ms natively (was 190), the worldgen's load 680 to 800 ms (was 580 to 700). Round 4: the
   light under the Veil warm (the sky's light takes the sun's colour, softened and warmed,
   golden in the evening), so that the blossom reads pink and the travertine cream (its
   texture paled halfway back); the water under the Veil a deep teal mirroring the underside;
   the shadow map read once under the Veil, the opaque pass 0.15 to 0.2 ms cheaper there at
   1080p High; the Lagoon's crowns smaller, rounder domes at varied heights, one broad oak in
   two olive; the drips in a few clusters, lianas under the lips; the wall mossier, its lianas
   1 in 2, up to 150 cliff trees. `Shape::new` 245 ms, the worldgen's load median 767 ms (was
   717). Still short of the vision: the light straight down is flat (the crowns part by their
   greens more than by their lit tops), the Lagoon's shallow pools seen from above stay green
   over their grass, and the haze under the Veil is thick in the far views.
