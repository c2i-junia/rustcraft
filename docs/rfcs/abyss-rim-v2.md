# The Abyss, first layer v2: the precipice

Spec of the redesign of the Abyss's first layer (the Rim, la Margelle). It replaces the Rim of
`docs/rfcs/abyss-act1.md` and moves the Hanging Woods under a cloud sea. Checked against
`main` 10bf0cd5. The vision the owner approved is the
artifact https://claude.ai/artifact/5vKGFa1pzYqV4NdSMM5bKL (renders of a voxel prototype, its
scripts in `tools/assetgen/archive/abyss_concept/`).

## Intent

The Act I Rim is an amphitheatre of regular tiers around a hole whose middle shows the sky: it
reads as a stadium. The first layer must instead be majestic and a little mysterious, so that a
player who reaches the edge wants to go down. The owner chose "the precipice": a sheer drop,
with no easy walk down from the edge, as long as it serves the whole.

## Goals

- From the lip, a single drop of about 120 blocks to a white cloud sea, the Veil, out of which
  rise leaning rock needles crowned with trees; across, 400 blocks away, a banded cliff with
  curtains of water falling into the clouds.
- Scale is readable: trees on far needles, waterfalls 120 blocks tall, a colossal broken arch,
  a path cut in the cliff, menhirs at the edge, birds circling over the void.
- No regularity anywhere: no fixed angle, no fixed spacing, no flat surface over 20 blocks in the
  void, no sky at the bottom of the hole.
- The engine gains only generic pieces: a cloud layer a worldgen declares over its sky wells, a
  white-out inside it, decorative flocks, looping sounds of blocks, a decorative falling-water
  block (pack data only).
- Everything shown in the vision artifact, in the game, proved by the same views taken with
  `e2e::places`.

## Non-goals

The bands under the Veil beyond what Act I has (the Hanging Woods stay, moved down); seals,
Rappel, creatures; a far-volume LOD of the wall (the owner's fourth decision, kept for later:
the wall needs a render distance of 25 chunks or more to be seen across). Diving pools are
decoration: the engine's water already breaks falls. The Veil does not breathe over the day in
this slice, and has no openings (both are noted as follow-ups).

## Decisions taken with the owner

| Question | Answer |
|---|---|
| Precipice or gentle cirque | Precipice |
| Height of the Veil | Top at y -40 (118 blocks under a lip at 78: within the 128-block vertical view) |
| The great needle above the lip | Yes: le Doigt, top at y 104 |
| The Hanging Woods | Kept, under the Veil |
| A wall LOD so it is never missed | Yes, but last and outside this slice |

## The shape

All heights are absolute; `r` and `θ` are measured from the site's centre column, `θ = atan2(dz,
dx)`. Every random number is a hash of the site (`draw`), never of a clock. The engine's ground
of a column, `g = terrain::surface_height(x, z)`, is an input of the shape (cached per chunk
column by the worldgen).

### Angular noise

`N(θ; k)` is a periodic value noise on the circle: `k` lattice values drawn from the site, eased
(smoothstep) in between, in [-1, 1]. `V(u, v; s)` is a 2D value noise with lattice spacing `s`.

### The mouth's outline

`R0(θ) = 196 + 16 N(θ; 9) + 6 N(θ; 31) + Σ bays`, a bay being `d · exp(-(Δθ / w)²)` with 4 bays
drawn from the site, 50 degrees apart at least, `w` in [0.12, 0.24] rad, `d` in [14, 30].

### The wall

`Rw(θ, y) = R0(θ) + bell(y) + bed_offset(y') + F(θ) + W(θ) + 1.5 V(200 θ, y; 9) - spurs(θ, y)`

| Term | Value |
|---|---|
| bell | `11 (1 - exp(-max(0, 78 - y) / 45))`: the wall recedes under the lip, which overhangs |
| beds | from y 160 down to -300, each 5 to 15 thick, set back by `o` in [-3.5, 4]; `y' = y + 5 sin(θ - φ) + 2 N(θ; 7)` (beds dip) |
| bed stones | `limestone` ×3, `white_terracotta` ×2, `light_gray_terracotta` ×2, `orange_terracotta`, `brown_terracotta`, `slate` (weights; picked by looking at the textures in Task 2) |
| flutes `F` | `2.2 max(0, sin(193 θ + 3 N(θ; 23))) + 1.5 max(0, sin(74 θ + 2 N(θ; 13)))`: vertical grooves |
| `W` | `2.5 N(θ; 47)` |
| spurs | 3, the largest the Belvédère: `d exp(-(Δθ/w)²) clamp((y - 20) / 50, 0, 1)^0.7`, `w` in [0.05, 0.07], `d` 46, then two in [18, 30] |

A column of the wall is: air for `r < Rw`; the skin, 4 blocks of the bed's stone, for `Rw <= r <
Rw + 4` and `y <= g - 3` (the engine's top 3 blocks of the lip stay grass and dirt); then the dam
(engine liquids become limestone) out to the widest `Rw` within 4 blocks up and down, plus the
skin, the margin and an angular drift bound; `Keep` beyond.

Moss (`moss`): the skin's top cell under air (every ledge of the beds), the skin within 14 of the
ground where `V > 0.15`, and patches where `V > 0.55`. Lianas (`abyss_liana`): from one in ten
cells under an overhang (rock above, air here), 3 to 20 long, straight down while in air.
Shrubs (`oak_leaves` mounds of radius 1 to 2) on 1.2 % of the moss ledges above the Veil.

### The Veil (no blocks)

`VEIL_TOP = -40`, `VEIL_BOTTOM = -90`: a band the worldgen declares to the engine (below). The
worldgen puts nothing there. (2026-12-07: the top raised to -30, the Veil 10 blocks thicker; the
bottom stays at -90, so nothing under it moves.)

### The needles

11, drawn from the site by rejection: centre at `r` in [40, 175], `rb + 14` from the wall at
least, `rb_i + rb_j + 18` apart at least.

| | Top | Base radius `rb` | Pool | Tree |
|---|---|---|---|---|
| le Doigt | 104 | 26 | yes | giant (trunk 3×3, 14 high, canopy radius 9.5) |
| two others | [40, 82] | [14, 17] | yes | one giant (9 high, radius 6), one small trees |
| eight others | [-6, 82] | [7, 15] | no | small trees when the top is over the Veil |

Axis `c(y) = c0 + lean (top - y) / 100`, lean in [-9, 9]². Radius `rb (0.34 + 0.66 f^0.55) +
skirt`, `f = clamp((top - y) / (top + 80))`, `skirt = 0.9 rb clamp((VEIL_TOP + 10 - y) / 60)²`
(widening into the Veil), times `1 + 0.16 V + 0.22 V'` (lumps), plus `0.4 o` (the beds) and
`1.4 max(0, sin(k α + φ))` flutes; the top 5 blocks rounded. Never nearer than 6 to the wall
(the skirt is clipped). Down to the floor. Stone of the bed at `y`, so the strata run through
the needles; grass on top, dirt under it; moss within 18 of the top; lianas under its lumps.

A pool: water 2 deep within `rad - 3` of the axis; on its side toward the centre of the shaft,
a notch 5 wide where it spills into a cascade sheet that hugs the needle down to the lake.

### The rivers and the cascades

3 rivers, at the 3 deepest bays: 8 to 14 wide, meandering out from the lip for 60 to 90 blocks
(`θc(r) = a + 0.10 sin(r / 37 + 3a) + 0.05 sin(r / 13)`). Water level `L` = the lowest ground
on the centre line, minus 1; water from `L - 2` to `L` on a `limestone` bed, banks faced in
limestone, the gorge above carved to air.

At the lip the river falls as a curtain of real water. (It was first `abyss_cascade`, a
decorative block with no collision and no flow; since `feat/abyss-falls` the worldgen lays the
fall the game's flow would leave, falling water at level 8 under a level-1 top, and worlds read
what they saved of `abyss_cascade` as falling water: see the pack's `rivers.rs` and `falls.rs`.)
The river goes on as a spout of limestone over the shaft out to `rs = min over y of Rw(θ, y) -
1.5` along its ray, and its water falls from the spout's edge, a block thick and as wide as the
river, down to the basin under it.

### The traces

- **Les Bornes.** 9 menhirs (`basalt`), at `2πi/9 + φ`, 9 blocks outside the outline, 2 by 2,
  7, 9 or 11 high on the ground, an `abyss_glyph` (light 10) 2 under the top. None on a river.
- **La Vire.** A path cut in the wall, from the lip at `θv` (clear of bays, spurs and rivers by
  0.2 rad), going clockwise down at 1 in 5 (arc at radius 200) to `VEIL_BOTTOM`. Its floor
  (`hewn_stone`) juts 2 into the void and runs 3 into the wall, with 4 of headroom carved; a
  post (`polished_basalt`, 2 high) on its outer edge every 9 blocks, a `lantern` on every third.
  It passes behind the curtains and through the spurs.
- **L'Arche rompue.** From the wall at `θd ± [0.15, 0.3]` (12 into the rock) to the Doigt's
  axis, deck at y 50, 13 wide, `hewn_stone` with `polished_basalt` edges and parapets every 6;
  underside `50 - 4 - 26 (1 - sin(π t))^1.5`; broken for `t` in [0.42, 0.62] with a jagged edge.
  From both broken ends hang 8 chains (`abyss_chain`), 30 to 80 long.

### Under the Veil: the Hanging Woods

The Act I ledges, bridges, galleries and hanging forest stay, on the new wall: `LEDGE_TOPS =
[-104, -144, -184, -224]` (the two upper levels, now in or above the Veil, go), a gallery behind
every ledge, tips 40 to 60 from the wall, bridges at the tips' mean radius plus 2. The Act I
waterfalls and their basins go (the rivers' curtains replace them). Bottom unchanged: rootstone
at -256, a lake from -255 to -252.

### Regions and bands

One box: `x, z ± 340`, y -256..=255 (outline, bays, rivers, bornes and their margins). Site:
`DRY_REACH 300`, `KEEP_OUT 350`. Bands: the Rim for y >= `VEIL_BOTTOM` within 330 of the
centre; the Hanging Woods under it. `/locate abyss` answers the centre at y 80.

## Engine pieces

Generic, none naming the Abyss.

### Veils (mod API 0.3.0, protocol 84)

A worldgen may export `veil() -> option<veil>`, `record veil { top: s32, bottom: s32, flock:
u16 }`; the SDK defaults to none. The server keeps it with the mod's sky well
(`SkyWell::veil: Option<Veil>`), sent in the join answer as today. The client draws, for each
well with a veil, a cloud sea: cells of 4 blocks over the well cells whose surface is under
`bottom`, a heightfield whose tops step around `top` (`± 6`, by 2), sides where a neighbour is
lower, a flat underside at `bottom`, with the clouds' material (`CloudMaterial`, `clouds.wgsl`)
nearly opaque, its own fade at the render distance. A camera inside it (in a well cell, between
bottom and top) gets a white `DistanceFog` of 0.5 to 10 blocks, as under water.

### Flocks (client only)

A veil with `flock > 0` gets that many birds: small dark V meshes flying a boids-like loop in the
well cells, 20 to 110 blocks over the veil's top, never under it; despawned out of 256 blocks.

### Block ambience (content)

A block may declare `ambience: "<sound>"` (looping, `sounds/<sound>.ogg`). The client counts
such blocks per meshed chunk and their centre; up to 4 loops play at the nearest centres within
64 blocks, the volume by distance and by count. `abyss_cascade` declared `waterfall` (falling
water now plays it); a new `waterfall.ogg` loop is made by `tools/assetgen/` (filtered noise), as the
game's other sounds.

## New pack content (`abyss.ron`)

| Block | Like | Notes |
|---|---|---|
| `abyss_cascade` | — | gone: an alias of `water`, read as falling water |
| `abyss_glyph` | `basalt` | light 10, amber glyph on chiseled slate |
| `abyss_chain` | `cave_vine` | `shape: Flora`, Pixel Perfection's `chain` texture |

Removed from the worldgen's use: the tiers' turf and the Rim's limestone faces (the blocks stay).

## Compatibility

`PROTOCOL_ID` 79 -> 80. Mod API 0.2.0 -> 0.3.0 (the probe and shaft fixtures rebuild).
`FORMAT_VERSION` unchanged. A world generated with the Act I Abyss keeps its generated chunks;
new chunks follow the new shape (a seam): accepted, as for any worldgen change before release.

The site moves for some seeds. `DRY_REACH` (216 -> 300) and `KEEP_OUT` (264 -> 350) grow with
the new shape, so `site()` rejects candidates it took before and picks another: seed 42's centre
went from (-312, 783) to (-798, 137). In an Act I world of such a seed the old shaft stays half
generated (its chunks already made keep it, the new ones around it are the engine's) and loses
its sky well, which follows the new site; `/locate abyss` points to the new site; and the new
shaft is carved only in the chunks still to be generated: where it overlaps land already
explored, those chunks stay whole and the shaft meets them in a seam (engine ground standing in
the void, or hanging over it). No legacy-site logic keeps the old place: the game is
unreleased, and this is the same break as the seam above, larger. The owner decides at merge.

## Left to the builder

The exact stones of the beds (by looking), the textures of the three new blocks, the flock's
flight, the sound. Each shape rule is pinned by a native test and looked at with the preview
tool before the game runs.

## As built

The game follows this spec but for these deviations, accepted as the lots were reviewed:

- **The lip.** Its top 3 rows, and all of the engine's over them (its trees, its plants), follow
  `Rw` at the row under them, not at their own `y`: a column of the lip is carved or kept
  whole, and no trunk is cut halfway or left hanging over the air carved under it. Within
  the skin (and beside a column's air), from the ground down to 8 rows under it, the lip is
  filled where the engine left air or a liquid (`Cell::Fill`, the inverse of a face), with
  grass on 2 of dirt on the skin's stone or moss, and keeps the engine's solids (its dirt, its
  stone, its ores): its caves just under its ground no longer open in the lip's face. Where
  its top stands over `ground` (an overhang), the filled ground is dirt, not grass, under the
  engine's block: no stripe of grass lies in the face. Over the ground
  of a kept column within 3 blocks of a carved one, the engine's leaves and vines are pruned
  (`Cell::Pruned`): a tree whose trunk stood on a carved column leaves none hanging.
- **The curtains.** A curtain is the river's width plus 3 wide, and its `rs` is the least wall
  radius across the river's width (not along its ray alone): the curtain never meets a flute or
  a bed that juts out, and no water of the river's edge meets the void beside it.
- **The Vire.** Its floor is 5 to 12 wide, not 2 + 3: its edges follow the least and the most
  of the wall over its headroom rows, so that it stays a path where the flutes and the beds
  wave.
- **The Bornes.** One may be nudged by up to ±0.4 rad from its `2πi/9 + φ`, and placed up to 25
  blocks outside the outline (not 9), to stand on ground clear of a river.
- **The pools.** A needle with a pool has water on its axis too (its pool is a full disc).
- **The centre.** The shaft's centre column can be rock under the Veil where the Doigt's skirt
  covers it: the column open from the sky to the lake is near the centre, not at it.
- **The rivers.** A river's band that meets the shaft again (a meander that comes back to the
  lip) ends in a limestone bank there, rather than falling a second time.
- **The sea's coverage.** The sea covers the well cells within 6 cells (48 blocks) of a cell
  lowered under the bottom, not those cells alone: one sample per 8-block cell missed the air
  beside the wall and around the needles' skirts, where the sky showed between the sea and the
  rock. Over the cells that are not lowered, it hides in their rock; `in_veil` follows it.
- **The white-out.** The camera's fog inside the Veil takes the sea's tint (its hour and its
  weather), not a fixed white: a white flash at night broke the scene.
- **Clouds and white-out in caves.** As the sea spreads 6 cells (48 blocks) from the lowered
  ones, over cells whose rock it hides in, its cubes can show in an engine cave within 48 blocks
  of the shaft, and its white-out (`in_veil` follows the sea) applies to a camera in an engine
  cave or a player's tunnel there, between y -40 (the Veil's top) and -64 (the bottom of the
  engine's world): accepted as rare.
- **The site.** `DRY_REACH` 300 and `KEEP_OUT` 350 (Act I: 216 and 264) move the shaft of some
  seeds (seed 42: from (-312, 783) to (-798, 137)); see Compatibility for an Act I world.
- **The veil's bounds.** The server keeps at most 256 birds (`Veil::MOST_BIRDS`; a flock flies
  in a time of the square of its birds, on every client, which clamps too) and a veil at least 7
  deep (`Veil::LEAST_DEPTH`: under it, `bottom` is lowered to `top - 7`, so that no cloud rises
  over the top asked).
