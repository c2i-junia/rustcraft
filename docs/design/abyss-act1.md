# The Abyss, Act I: the world generation of the Rim and the Hanging Woods

Spec of the first slice of the Abyss mod (`data/content/abyss/`). Checked against `main`
1aeb9bc5 and `feat/ombilic` a68c76f3. The plan is `docs/plans/abyss-act1.md`.

> **Superseded in part.** The Rim of this spec (its tiers, ramps, consoles and waterfalls) is
> replaced by the precipice of `docs/design/abyss-rim-v2.md`, which also moves the Hanging Woods
> under a cloud sea (their two upper ledges go). The rest stands as written here.

## Intent

Somewhere in each world the land opens on a shaft 400 blocks across. This slice generates its
first two bands, and nothing else: the Rim (la Margelle), an amphitheatre in daylight, and the
Hanging Woods (les Pendants), forests hung under giant ledges, down to a provisional bottom at
y -256. The shape is the pack's, written in Rust compiled to WebAssembly; the engine gains only
what any deep worldgen mod needs.

The owner asked to compile the game as little as possible: every engine change is in one lot,
and the shape is written, tested and looked at natively, without the game.

## Goals

- A shaft a player can find (`/locate abyss`), walk down the Rim of, and see lit by the sky to
  its bottom.
- The shape is a pure function of the seed, in the pack's plain library `common`, with native
  tests and a native picture tool.
- Three generic engine changes, none naming the Abyss: the world floor follows the packs'
  regions, the client learns where a pack opened the sky, a worldgen can keep away from the
  engine's unique structures.

## Non-goals

Rappel, ropes, climbable lianas, creatures, seals, regions with haze or titles in the client,
the cloud ring, the far view, diving pools on ledges, the bands under y -256. A safe way down
the Hanging Woods on foot is not promised: ledges are 40 blocks apart, and the tools of the
descent come later. Known and accepted: the vertical view stays 128 blocks, so the opposite wall
and the bottom are not seen from the rim; the engine's hostiles spawn in the dark galleries and
under the ledges; under a ledge below y -40 the engine announces "The Furnace"; the client's
maps draw the land as the seed makes it, without the hole; a village or a dungeon the site
selection cannot see may be cut by the mouth.

## The shape

All heights are absolute. Distances `r` are from the centre column of the site, on whole blocks
(`dx² + dz² < R²`). Angles turn with a phase drawn from the seed.

### Site

200 candidates drawn from the seed, 800 to 1100 blocks from the origin (Ombilic's placement). A
candidate nearer than 264 blocks (232 + 32) to a box of `terrain::reserved()`, measured in x
and z to the nearest point of the box, is passed over.
Its wetness is how many of the points of a 9 by 9 grid, 54 blocks apart, within 216 blocks of
it, have their surface under the sea level (in this engine all open water lies at the sea
level, so this counts rivers, lakes and seas). The first candidate with none wet is the site,
else the least wet.

Ombilic read the biome tags for rivers and the lair's centre directly; a mod has neither. The
surface height is enough for the first, and one new import gives the second.

### The Rim, y >= 0

Superseded by `docs/design/abyss-rim-v2.md`.

| Value | |
|---|---|
| `TIER_HEIGHT` 6, `TIER_WIDTH` 4 | a tier |
| air radius at `y` | `min(152 + 4 * (floor(y / 6) + 1), 232)` |
| lip (y 0 to 5) | radius 156, its tread at y -1 from 152 |
| mouth (y 66 to 71) | radius 200: 400 across, 12 tiers under y 72 |
| above y 72 | the tiers go on up the hills, to radius 232 (`MOUTH_MAX`) |

The Rim only carves and faces: a tread's top block becomes grass, a riser limestone, where the
engine made ground; where the land is lower than a tier there is no tier. Nothing is built in
the air of the Rim.

**Ramps.** Eight, 45 degrees apart. A straight radial stair is not climbable (a tier rises 6 in
4, a jump is 1), so a ramp is one flight per tier: six steps of one block, two wide, along the
riser, the flights of consecutive tiers running opposite ways so that a ramp stays at its
azimuth.

**Waterfalls.** Four, between the ramps (22.5 degrees + 90 k). Each is still water: a groove of
sources across each tread, a column of sources down each riser, then a column from the lip down
to the lake or to a basin on the first ledge under it (two of the four always meet a ledge).
In the Rim the water too only faces the ground: none stands over land lower than a tier.

### The Hanging Woods, -256 <= y < 0

| Value | |
|---|---|
| wall radius | 152 at y 0, 150 at y -128, 140 at y -256, linear between |
| waver | `12 * min(1, -y / 24) * (0.6 sin(3a + p0 + y / 97) + 0.4 sin(7a + p1 - y / 53))` |
| wall skin | 4 blocks of rootstone (`abyss_rootstone`) over what the engine made, air excepted |
| guaranteed void | every cell with r < 90 is air, from y -1 to y -251 |
| ledges | 6 levels, tops at y -24, -64, -104, -144, -184, -224; 3 per level, 120 degrees apart, each level turned 40 degrees from the one above; reach 40 to 60 from the wall, its tip between r 90 and r 106 (out of the void, under the bridge), half-width 24 to 32, 8 thick at the wall and 3 at the tip, flat on top |
| root bridges | one per level between two neighbouring ledges, 3 wide, along radius 108, sagging at most 6, walkable |
| galleries | one behind each ledge of the four lower levels (12): 5 by 5, floor level with the ledge, winding out to r 280 or more, ending in a round chamber of radius 9 whose centre stays within 309 blocks of the site along x and along z; all under y -72 |
| hanging forest | under ledges and bridges: foliage up to 6 thick, lianas 20 to 40 long, none where it would not leave two cells of air over what is under it, hanging roots 1 to 3, amber (light 12) in the undersides and the chambers |
| bottom | rootstone at y -256, a lake of water sources from y -255 to y -252 across the shaft |

Under y -64 the engine's world is whole bedrock: the galleries, which stay under y -72, meet no
cave and no liquid.

### Regions

Two boxes, declared at `init`: the shaft, `x ± 236, y -256..=255, z ± 236` (the mouth's 232 and
the 4 blocks of its liquid margin), and the galleries,
`x ± 320, y -256..=-72, z ± 320`. No cell outside them is changed (a test scans for it).

### Blocks

Engine blocks: `grass`, `limestone`, `water`. New, in `abyss.ron`: `abyss_rootstone`,
`abyss_root`, `abyss_hanging_leaves`, `abyss_liana`, `abyss_hanging_roots`, `abyss_amber`.
Textures: `HangingRoots.png` and `LivingAmber.png` from `feat/ombilic`, the others from Pixel
Perfection (CLAUDE.md), drawn only when it has none.

## Engine decisions

### World floor (server only, no protocol change)

`FALL_LIMIT` (-114), `VOID_Y` (-128) and the depth statistic hang on the constant
`WORLD_BOTTOM`. All three are read by the server alone, so the floor becomes a value of the
server's `ChunkMap`: the lowest `min.y` of the regions the worldgen mods declare, never above
the engine's bottom. A player falls out 50 blocks under it, an item 64. With the Abyss: floor
-256, limits -306 and -320.

### Sky light (protocol 66)

Where the chunks above a cell are not loaded, the client's `TerrainPrior` says ground under the
seed's surface, so everything deeper than the vertical view would be dark. What the prior needs
is exactly a surface per column, so that is what a pack gives: a new export of the `worldgen`
world, `surface(x, z) -> option<s32>`, the height of the surface block of the column once the
pack changed it. At load the server samples it every 8 blocks over the footprint of the pack's
regions (81 by 81 cells for the Abyss, 13 kB) into a `SkyWell`, sent once in the answer to a
join. The client's `TerrainSurfaces` reads the wells before the noise. The server loads its
worldgen mods before it answers the first join (today it does at the first input), and keeps
the wells beside its mods.

Considered:

- *A coarse 3D air mask.* More general (overhangs), ten times the data, and the prior is a
  height per column anyway: ledges are within the loaded chunks when they matter.
- *Shapes declared by the pack (cylinders).* Cheap, but wrong under every ledge and along the
  wavering wall as soon as the top of the shaft is unloaded.
- *The client runs the pack's wasm.* Mods are server-side by design.
- *Ombilic's way*, the shape compiled into the client: not a mod.

Limits: a worldgen reloaded while players are connected sends no new wells (they rejoin); a
well is 8 blocks coarse, which only shows where the chunks above are not loaded.

The same wells keep the engine from putting its animals in the hole: no animal is born, and no
herd returns, in a column a pack lowered.

### Liquids (pack only)

A generated chunk schedules no flow (`server/src/world/flow.rs`): a lake a pack cuts open
stands still until a block beside it changes, then pours. The pack therefore leaves no liquid
within `LIQUID_MARGIN` = 4 blocks of its air: in the Rim, the cells of that ring that the engine
filled with water or lava become limestone (`Cell::Dam`), as do those within 4 blocks under the
lip; under y 0 the wall skin, 4 thick, replaces them. The dam takes the engine's water plants
(kelp, seagrass), which hold the water they stand in, for that water. The margin is for the
engine's liquids: the pack's own waterfalls stand in it. No engine change.

### Waterfalls (pack only, one engine test)

A worldgen writes block numbers, so it can place sources only, never falling water. Read from
`flow_step`: a column of sources, once a block placed beside it disturbs it, wets three of its
neighbouring columns with falling water (not the one away from the block, beside which no cell
changed) and nothing more, since a falling cell over water does not spread; only the water that
lands on the block spills farther, under it. So a waterfall
is a column of sources, and each of its cells rests on water or on a block. A test in `flow.rs`
pins the bound. Considered: a non-flowing waterfall block (a new liquid in the engine, for a
look we can have now) and a single source at the top (nothing falls until a player touches it).

### Mod API 0.2.0

`rustcraft:modapi@0.2.0`: `terrain::reserved() -> list<region>` (the lair of the Ember Mother,
when the world has one) and the `worldgen` export `surface`, which the SDK defaults to none. A
component built for 0.1.0 is told to rebuild, as today. A gameplay mod reads the same ground as
its worldgen from its `init`: the server gives it the world's seed, settings and lair before
the generator exists, where today `init` reads the ground of seed 0.

## The old pack

The pack on `main` is a 12-block test shaft whose gameplay (seals, glass moths, the Drizzle) is
the worked example of `docs/MODS.md` and of nine integration tests. It moves whole to
`server/tests/fixtures/packs/shaft/` and keeps both roles; its content names keep their
`abyss_` prefix, and it is no longer part of the game. The new pack's gameplay is small:
`/locate abyss`, and the titles "The Rim" and "The Hanging Woods", shown once to each player.
A world saved with the old pack keeps its shaft, whose blocks become placeholders
(`server/tests/removed_pack.rs`).

## Left to the builder

The exact plan of ledges, bridges, galleries and flora within the numbers above; the look of
the flights and grooves; the textures. Each is bounded by a property test in the plan, and
looked at in the pictures of the native tool before the game is ever run.

## Compatibility

`PROTOCOL_ID` 65 to 66. `FORMAT_VERSION` stays 8. Mod API 0.1.0 to 0.2.0.
