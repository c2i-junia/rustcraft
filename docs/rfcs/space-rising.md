# Space, wave 2: Rising

Status: built on feat/space-rise, 2026-12-11.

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

## As built — lot 1 (Vault and declared bodies)

Built on `feat/space-rise`, 2026-12-10.

**Mod API** (`crates/modapi/wit/modapi.wit`, world `worldgen`, additions to 0.3.0 listed in
`docs/MODS.md`): `record vault { fade-bottom: s32, void-bottom: s32 }`, `record body { centre:
block-pos, half: f32, strength: f32, look: block-id }`, `export vault: func() -> option<vault>`
and `export bodies: func() -> list<body>`, asked once at load after `zones`. SDK
(`crates/modapi`): `Worldgen::vault(&self) -> Option<Vault>` and `Worldgen::bodies(&self) ->
Vec<Body>`, both empty by default, their glue in `worldgen.rs` and `worldgen!`; `Vault` and
`Body` re-exported at the crate's root and in the prelude. A pack declares them so:

```rust
fn vault(&self) -> Option<Vault> {
    Some(Vault { fade_bottom: 400, void_bottom: 1500 })
}

fn bodies(&self) -> Vec<Body> {
    vec![Body { centre: BlockPos { x, y: 4200, z }, half: 192.0, strength: 0.4, look: regolith }]
}
```

**Server** (`server/src/mods/worldgen.rs`): `WorldgenPack::{vault, bodies}`, asked in `compile`
after the zones (`ask_vault`, `ask_bodies`) and converted by `vault_of` and `declared_of`, which
refuse a void not above its fade, a half size not over 0 or over `MOST_BODY_HALF` (1024), a
strength out of `0..=1` (NaN included), a centre farther than `MOST_BODY_CENTRE` (2²⁴) along an
axis, and a look of no block: the operators are told (`Mod <pack>: its vault left: …`, `its
body <n> left: …`) and the rest of the pack loads. `WorldgenMods::vault()` is the first pack's
(by name) that has one, `WorldgenMods::bodies()` those of every pack in that order. `Mods` keeps
them beside the sky wells (`Mods::vault()`, `Mods::declared_bodies()`), and
`Mods::set_worldgen_on(&mut ChunkMap)` gives a map the wells' columns, the zones, the vault and
the bodies (beside the islets it has, replacing the declared ones it had); `load_generator` and
the worldgen reload both call it.

**Shared.** `shared::world::Vault { fade_bottom, void_bottom }` (`shared/src/world/vault.rs`):
`Vault::new(fade, void) -> Option<Vault>` (none unless `void > fade`) and `weight_at(y) -> f32`
(1 up to `fade_bottom`, 0 from `void_bottom`, linear between with the span taken in integers,
never rising). `ChunkMap::vault()`, `set_vault(Option<Vault>)` and `world_pull(y) -> Pull` (down,
the vault's weight, `Pull::WORLD` without a vault). `crystals::select_pull` falls back on
`map.world_pull(point.y)` where it returned `Pull::WORLD`, and the fast path of
`crystals::body_pull` returns `world_pull(centre.y)` (the world's whole in a liquid, as before),
so players (`movement::weight_at`, the boots' `keep_hold`), dropped items and every projectile of
`arrow::pull_on` weigh by it. Zones' `Pull`/`Outward`, crystals and bodies keep their own weight.
`shared::world::DeclaredBody { body: Body, look: BlockId }` (`bodies.rs`, `Body` is now
`Serialize`); `Bodies` holds them beside the given bodies and the islets:
`Bodies::with_declared(Vec<DeclaredBody>)` replaces the declared list, `Bodies::declared() ->
&[DeclaredBody]` reads it (with the looks, for lot 4's impostor), and `may_reach`, `reaching`
(given, then declared, then the islet of the region), `near`, `lowest_cell` and
`chunk_boxes_near` see them.

**Login and client.** `AuthRegisterResponse::vault: Option<Vault>` and `bodies:
Vec<DeclaredBody>` (`shared/src/messages/auth.rs`); the client sets them in
`client/src/network/setup.rs`: `set_bodies(generation.bodies(seed, noises).with_declared(
message.bodies))` and `set_vault(message.vault)`. Later lots read them on the client from
`ChunkMap::vault()` and `ChunkMap::bodies().declared()`. Protocol:
`crates/protocol/changes/vault-and-declared-bodies.md`.

**Mobs.** `body_gravity` gives mobs only a way, so they keep the world's whole weight in the
vault, as TNT, minecarts and mounts (which read no pull). No hostile spawns where the world
weighs less than whole (`spawning::weighs_whole`, on a floor and in water), nor any animal
(`wildlife::ground`).

**Reach of a big body.** A body of half size 192 has a box of about 50 chunks a side.
`ChunkReach::bodies` keeps its box only when its columns lie within the render distance and it
has chunks within `max(distance, BODY_VERTICAL_REACH) + MAX_REACH_MARGIN` up or down, and
`well_offsets` clips the box to the render distance across and to `max(distance, 16)` up and
down: next to the moon, at most the box of the wells' reach ((2d+1)² × (2·max(d,16)+1) chunks,
the inside of the moon included, generated and sent as solid chunks), from the ground under it
nothing. `chunk_boxes_near`, `near` and `BodyShadows` are a filter over the declared list (one
body), and `Body::lowest_cell` is a fourth root and at most a step: no cost that grows with the
size. Unchanged; a test checks the clip.

**Flight.** A flyer already takes a body's gravity (`regravitate` turns flyers too); a Creative
flyer that stops flying in a big body's field falls onto the face under it, from any gravity:
nothing to fix.

**Known limits.** Mobs, TNT, minecarts and mounts keep the world's full weight up there. A
worldgen reload changes the server's vault and bodies, but players already connected keep what
they were sent at login (as the sky wells). The engine never generates a declared body's
blocks: without its pack's `generate`, a body pulls toward nothing.

**Tests.** `vault::tests` (a vault upside down or flat is none; the weight is whole below the
fade, none above the void, never rising between); `movement::tests`
(`the_world_weighs_less_as_one_climbs_the_vault_and_whole_without_one`,
`a_flyer_who_stops_flying_above_the_void_drifts_and_falls_without_a_vault`,
`a_client_resumed_from_the_servers_state_in_the_vault_weighs_as_the_server`,
`a_body_a_pack_declares_pulls_a_player_onto_its_face`,
`a_flyer_who_stops_flying_in_a_big_bodys_field_falls_onto_the_face_under_it`); `dropped_items`
(an item above the void floats, one in the fade falls slower); `bodies::tests` (declared bodies
pull beside the islets, a new list replaces the old); `reach::tests` (a moon's chunks are
reached no farther up or down than an islet's); `spawning::tests` (no hostile where the vault
lightens the world); `mods::worldgen::tests` (a nonsense vault or body is left);
`simulation::tests` (the probe's vault and body reach the server's map); `mods_worldgen` (the
first vault of two packs is kept and the bodies of both); `mods_hooks` (the join answer carries
the vault and the bodies). The probe's worldgen (`server/tests/fixtures/packs/probe`,
`probe_core::Diagonal`) declares a vault (`VAULT`, another in its second build) and one body of
stone.

## As built — lot 2 (The pack space)

Built on `feat/space-rise`, 2026-12-11.

**The pack** (`assets/content/space/`): `pack.toml` (id `space`, en "Space", fr "L'Espace",
`ContentPack`, `modapi = ">=0.3"`, `default_enabled = true`, capability `worldgen`, `features =
["space"]`), `space.ron` (its two blocks), and `mod/` (a workspace of `common`, a plain library
with its native tests, and `worldgen`, built to `worldgen.wasm` by `just build-mods space`; no
gameplay). `tools/dev/check.sh` runs `common`'s native tests beside the Abyss's; `build-mods.sh`
and its clippy loop find the pack by its folder. The `full` experience
(`assets/experiences/full.ron`) has it on beside the Abyss, so a new world of the default
experience gets it; `shared::features::ids::SPACE` names it. A world made before it (whose
`world.ron` lists its packs) does not get it: its packs are kept as they were saved. A world with
no manifest runs every pack, Space included. `ActiveFeatures::all_default()` (what the client
takes when the server sends no features) still lists the Abyss only.

**The worldgen** (`mod/worldgen/src/lib.rs`, thin over `common`): `vault()` is `Some(Vault {
fade_bottom: 400, void_bottom: 1500 })` (`common::FADE_BOTTOM`, `VOID_BOTTOM`); `bodies()` the
Pâle: its centre, `HALF` 192, `STRENGTH` 0.4, look `space_regolith`. `init`'s regions: the band
y 2 000 to 7 000 (`BAND_BOTTOM`, `BAND_TOP`) over x and z within ±2²⁴ (`EXTENT`, the farthest the
engine places a body; the sky well is not sampled over a span so wide), and the Pâle's box (inside
the band). `generate` lays `common::Space::fill_chunk`'s materials and has each crystal face its
holder (`set_facing`). A chunk under `FADE_BOTTOM` is answered at once with nothing.

**La Pâle** (`common/src/pale.rs`). Its centre: y `CENTRE_Y` 4 200, `DISTANCE` 800 blocks from
the origin's column, at an integer point of that circle drawn from the seed (no trigonometry:
the same in wasm and natively). Its cells are the engine's `Body::holds_cell`, computed in the
same `f32` operations (`x⁴ + y⁴ + z⁴ < h⁴`). On each face, `CRATERS_PER_FACE` (14) craters
are drawn (fewer when a draw lands nearly on another's middle), radii 6 to 40, the smaller far
more often (`6 + 34 t³`); each lies within `FACE_LIMIT` (0.74 of the half size) of its face's
middle, rim included, so that it never reaches an edge, and is cut along its face's normal: its
ground is a height over that face's own surface (`(h⁴ - u⁴ - v⁴)^¼`), a parabolic bowl `0.3 r +
1` deep rising to a rim `0.11 r + 1` high at its radius and falling back to the surface at 1.5
radii. The larger are laid first, so the smaller cut them. A cell is solid where the body holds
it, but in a bowl where the ground is lower and on a rim where it is higher. Under the ground:
regolith 3 to 5 blocks deep (in patches of 5 blocks), the depth taken along the face's normal to
the cratered ground and along the other axes to the body's surface (near an edge, the next face
is nearer); then `space_anorthosite`, with 600 balls of `meteoric_iron_ore` (radius² 2 to 6) at
least 9 blocks deep. The floors of craters at least 7 deep hold 2 blocks of ice within 0.45
radii of their middle. Craters of radius 12 or more hold, 45 times in 100, one or two lit gravity
crystals in the air over the bowl at 0.8 radii, facing the wall beside them where there is one,
else the ground under them. Nothing generates outside the Pâle's box in its region.

**The Éboulis** (`common/src/scree.rs`). Cells of `CELL` 48 blocks, the band's whole ones (y 2 016
to 6 959); a cell holds an asteroid 10 times in 100 (`CHANCE`, drawn by splitmix64 from the seed
and the cell), its centre at least `MOST_REACH` (19) blocks inside the cell, so an asteroid lies
wholly in its cell and a chunk asks the one to eight cells it meets only. None whose box's
nearest point lies within the Pâle's field plus `MARGIN` (32) blocks, in the field's norm. Half
size 3 to 14 (`3 + 11 t²`), each axis stretched 0.8 to 1.1; the shape is `0.5 Σx² + 0.5
√Σx⁴ < 1 + 0.35 n`, between a ball and a rounded cube, `n` a value noise on a 5-block lattice.
Kinds: rocky (stone patched with gloomrock, 45 %), dark (gloomrock patched with stone, 35 %) and
icy (an ice heart within 0.55 of the norm under a rocky crust, 20 %); grains of 2 blocks are
meteoric iron (2.5 %), iron (1.5 %) or copper ore (1.5 %). From the spawn at y 3 000, about
fifteen lie within 140 blocks.

**Blocks** (data, in the pack's `space.ron`, prefixed as the Abyss's): `space_regolith`
("Regolith", "Régolithe"; `like: "gravel"`, drops itself, a shovel digs it) and
`space_anorthosite` ("Anorthosite"; `like: "stone"`, drops itself). Pixel Perfection has no
regolith: `SpaceRegolith.png` is our Gravel turned a pale cool grey; `SpaceAnorthosite.png` is
Pixel Perfection's calcite cooled to a grey white; both drawn by
`tools/assetgen/space/generate_space_textures.py`, credited in `docs/ressources.txt`. Codex
entries `codex.item.SpaceRegolith` and `SpaceAnorthosite` in `en` and `fr`, the game's two
languages. The darker rock of the asteroids is the existing `gloomrock`, their ice `ice`.

**Deviations.** The block is `space_regolith`, not `regolith`: a pack prefixes its names
(docs/reference/content-format.md). A second block, `space_anorthosite`, is the pale stone
under it: no pale grey stone existed (limestone is yellow, geodestone the crystal caves' lilac,
travertine the Abyss's). The rims rise up to 6 blocks over the body's surface (`RIM_ABOVE`): the
only cells laid outside the declared body.

**Known limits.** The world of an older manifest does not get the pack (above). The side faces
and the underside are dim until lot 3's light of the Void (pictures, below). The Pâle is
looked up per cell against a few craters and veins filtered per chunk; its inside chunks are
whole anorthosite and generated as such when the reach takes them (lot 1). No preview tool: the
shapes were looked at in throwaway slices and in the game.

**Tests.** `common` (native, `--profile mod-test`): the same seed gives the same Pâle and
asteroids, another seed moves the Pâle; the Pâle hangs 800 out over the Void, its box off the
spawn's column; no asteroid's box comes within the Pâle's field; nothing is generated under the
fade and the regions start over it; a chunk of the band with no asteroid around is empty and one
with an asteroid is not; the Pâle's heart is solid and the top of its top face regolith (or ice or
a crystal in a crater); the body's cells are the generated cells but in the craters (bowls cut
in, rims raised, within `RIM_ABOVE`), around the faces, edges and corners; every crystal faces a
block that holds it. Server (`server/tests/space_pack.rs`): a world with the pack has its vault
and the Pâle in its map, whose field pulls onto its top, and the chunks at its top hold blocks,
regolith among them; along an edge, the blocks are exactly the engine's `Body::holds_cell`.
`experiences::tests` reads the packs on in `full` from the manifests (`default_enabled`).

**Pictures** (`assets/content/space/mod/places.txt`, seed 42, the Pâle's centre at x 258,
z -757), taken in `--release`, saved in
`target/ui-snapshots/e2e__places__snapshot_the_places_of_a_file/`: `top_across` and `top_over`
(standing on the top face: craters of every size with raised rims, the young cutting the old,
ice on the deeper floors, the face curving away to its edges), `side_along` and `side_face` (the
east face: a crater cut sideways, ice at its heart), `edge` (the north-east edge, its terraces),
`scree_north`, `scree_east` and `scree_near` (asteroids of stone and gloomrock over the spawn at
y 3 000). The sky was already black (lot 3 at work). The side faces and the edge are dim and the
edge's terraces read as stripes in the grazing light: the sky light still comes down +Y only;
lot 3's light of the Void, from every side, is what lights them.

## As built — lot 3 (The look of the Voûte)

Built on `feat/space-rise`, 2026-12-11. All of it is in the client, most under
`client/src/world/vault_look/`; nothing in `shared/`.

**One number.** `VaultRise` (a resource; `vault_look::rise_at(vault, y) = 1 - weight_at(y)`):
how far up the vault the camera of the world is (the player's, not a portal camera's), 0 up to
`fade_bottom` and without a vault, 1 from `void_bottom` up; `vault_rise_system` sets it in
`PreUpdate` from `ChunkMap::vault()`. Every curve of the look is a pure function of it in
`vault_look/mod.rs`, each exactly today's at 0: `sky_lift`, `sky_dip`, `vault_sky`
(`sky_darkness`), `star_visibility`, `horizon_dip`, `cloud_presence`, `above_the_weather`,
`haze_presence`, `ambient_gain`, and in `globe.rs` `curvature` and `presence`. Lot 4's impostor
reads `VaultRise` and these the same way.

**The black sky.** Bevy's physical sky is kept and drawn as from higher in its air:
`lift_the_sky` moves the `Atmosphere` entity's `GlobalTransform` (which Bevy's
`extract_atmosphere` turns into `world_to_atmosphere`) down by `sky_lift(rise) = 100 km ×
rise²`, so that the camera stands at the top of Bevy's 100 km of air at `void_bottom`: the sky
goes dark blue, then black, the sun stays, and the environment map and what reads it (the
chunks' fade, the water) follow. Bevy's planet then starts `sky_dip(rise)` (a sine) under the
camera's horizontal: the horizon skirt (`HorizonMaterial::lowered`, `horizon.wgsl`) lowers its
top as much and takes its colour from `sky.wgsl`'s new `sky_under_horizon(dir, dip)` (the sky
just above that lower horizon, `horizon_direction_under`, from a blurred mip, darkening to black
deeper under it); `horizon_direction` and the look at `dip` 0 are unchanged. The haze layer of
the light shafts fades out (`haze_presence`). The black sky no longer fills the faces turned
from the sun: `scale_sky_light` multiplies the physical sky's ambient light by
`ambient_gain(rise)` (×7 in the Void). Shaders Off: `underwater_fog_system` darkens the sky of
the hour toward black (`vault_sky`), the clear colour and the fog with it.

**Stars and sun.** `CelestialParams::horizon` (`horizon_dip`, up to 1.1 in the Void):
`celestial.wgsl` fades the sun, the moon and the stars under `-horizon` instead of the
horizontal. Stars: `star_visibility(night, rise) = max(night, smoothstep(0.1, 0.9, rise))`, so
they show by day from about y 510 and fully from the Void.

**Weather and clouds.** `ClientWeather::above_clouds` (set with the rise, `above_the_weather`,
whole 55 blocks over the fade): `open()` is `(1 - under_veil)(1 - above_clouds)`, so the rain,
the snow, their sound and the overcast stop above the clouds of the vault, as under a veil. The
clouds' opacity is scaled by `cloud_presence` (gone by rise 0.3, y 730): the edge of their disc
never shows from above.

**The globe** (`vault_look/globe.rs`, `globe.wgsl`). Built and drawn only while `rise > 0`;
nothing on the ground, nothing without a vault (the entity is despawned, `GlobeReach(None)`).
One mesh of rings around the camera's column (`globe_mesh`): `SIDES` 160 vertices a ring, the
first a cell apart (`cell = height / 40`, 4 to 128 blocks), then as far apart as the vertices of
a ring, out past the horizon of the sphere or `FARTHEST` 8 192 blocks: 8 000 to 17 000
vertices. Each vertex reads the column at the node of a power-of-two grid as fine as its ring
(`TerrainSurfaces::column(x, z)`: the sky wells' surface where they have one, else the noise
height, and the biome): land at its height in its biome's `map_colour`, the sea flat at
`SEA_LEVEL` shading to deep blue, a well under sea level darkening as it deepens (the Abyss is a
pit), all `INSET` 2 blocks under the surface so that loaded chunks cover it. Vertices are at
their place in the world, so the ground slides under the player block for block; the mesh is
built again on the async compute pool (55 to 130 ms there, never on the main thread) only when
the camera is more than 4 cells from where it was built, its cells' size changed by a quarter,
or it must reach farther (`GlobeShape::fits`). It keeps its own `TerrainSurfaces` from
`WorldBiomes` and `WorldSkyWells` (the meshing's exist only once a chunk is meshed, never for a
player who joins up there). Material: `GlobeMaterial = ExtendedMaterial<StandardMaterial,
GlobeLook>`, lit by Bevy's sun, moon and ambient, no fog, prepass or shadows,
`NoFrustumCulling`. `globe.wgsl` bends each vertex, around the camera that draws it, onto a
sphere of radius `1 / curvature(rise)` (`rise² / 4 000`: flat at the fade, 4 000 blocks from the
Void up); `presence(rise)` (whole by rise 0.2) fades it in from the horizon's colour, its far
edge fades into `sky_under_horizon` over `[0.55, 1] × FARTHEST`, and `GlobeParams::daylight`
(`graphics::daylight`, now public) dims it to 0.15 at night. The skirt stands past it
(`GlobeReach::skirt_radius`). Player builds are not on it.

**The light of the Void** (`lighting.rs`, `LightVolume::light_from_every_side`). When the map
has a vault, after the light comes down from above, the cells from `void_bottom` up take the
open sky's light along +y, ±x and ±z from outside the box the mesher lights, less what each
cell stops, then the light spreads as before: the sides and underside of a body are lit, rocks
over rocks cast no column of shade, a cave closed along every axis stays dark. The copies of
the map the meshing and the dropped items' light read (`render.rs`, `dropped_items/light.rs`)
now carry the vault; before, `ChunkMap::default()` dropped it. Cost
(`bench_light_of_the_void`, release, a chunk's 3×3×3 volume, machine shared): 0.25 ms a chunk
under the sky, 0.68 ms in the Void, on the meshing workers.

**Tests.** `vault_look`: below the fade and without a vault every curve is today's; in the Void
the sky is black, the stars shine by day, the clouds are gone, the ambient grows and the lift
passes Bevy's air; star visibility never falls and the sky never brightens with height; no rain
nor snow above the clouds; the physical sky stands where Bevy puts it below the fade and sinks
above. `globe`: flat at the fade and bending more with height; a built globe serves until the
camera moves far or climbs much; the mesh faces up, reaches its extent and lies under the
ground; the sea is flat and a sky well is a pit. `lighting`: in the Void a cell open along a
side takes the whole sky and a cave stays dark (and nothing changes without a vault or below
it). `places` parses a `vault F V` line (a vault set on the client, for worlds without a pack).

**Pictures** (`--release`, seed 42 with the pack `space`, centred on the Pâle's column as its
`places.txt`, over the spawn and beside the Pâle; in
`target/ui-snapshots/e2e__places__snapshot_the_places_of_a_file/`): `01_y600` (the globe flat,
dim under the last of the air), `02_y1200` (curved, black sky with stars, the blue limb of the
air), `03_y3000` and `04_y3000_down` (a small planet in black space among the Éboulis, land,
seas and biomes), `05_y3000_night` and `06_y3000_night_scree` (the same at midnight, dark as
the asteroids), `07_void_pale_side`, `08_void_side_face` and `11_void_underside` (the Pâle's
side and underside readable, the underside lit by the light of the Void).

**Known limits.** The blue limb of Bevy's air stands at `sky_dip` (7 to 10° under the
horizontal), above the globe's own limb (30 to 55° under it from y 1 200 up): a band of black
space lies between them. The clouds' look is not carried onto the globe. Lightning flashes
still light the sky up there. Player builds are not on the globe. The Void light leaks through
the unloaded chunks around the lit box (they count as open sky). Unloaded ground under y 380
still shows the dark skirt below the horizon, as before this lot.

## As built — lot 4 (The far Pâle and polish)

Built on `feat/space-rise`, 2026-12-11.

**The far impostor** (`client/src/world/vault_look/far_bodies.rs`, `far_bodies.wgsl`). Each
body of `ChunkMap::bodies().declared()` has one entity `FarBody` (spawned when the list changes,
despawned with it; none without a declared body), its mesh built once at the body's middle: a
cube of `CELLS` (48) × 48 squares a face pushed onto the superellipsoid of `Body` (exponent 4),
`INSET` (16) blocks under the surface in the body's norm, its normals the gradient of the norm.
The inset is deeper than the Pâle's deepest crater bowl (`0.3 r + 1`, r ≤ 40), so a crater whose
chunks are loaded never shows the shell across its bowl, rather than lot 3's 2 blocks; the norm
growing no faster than the distance, the shell is at least as deep along any line. Back faces
are culled (Bevy's default): from inside a crater, a cave or a shaft the camera is inside the
shell and sees nothing of it; within `NEAR` (24) blocks of the camera the fragment shader
discards it, for a shaft dug deeper than the inset. Colour: the look block's `MinimapColors`
(the mean of its top texture, the minimap's grey when unknown), patched by two octaves of a value
noise over the directions and by `CRATERS_PER_FACE` (14) craters a face drawn from the body's
centre (darker bowls, lighter rims). The pack's own craters live in its wasm, which the client
does not link: these are painted alike, not the same. Material `FarBodyMaterial` (a plain
`Material`, no prepass nor shadows, `NoFrustumCulling`, `NotShadowCaster`): the shader lights it
on screen by the direction of the sun (`sky_rotation(sky_tick) * Z`, below the ground by night,
so a moon seen from under it is full), `SUNLIT` on the faces turned to it, the ambient
`GROUND_AMBIENT` + `VOID_AMBIENT × rise` on the others (about as dark as the sides of its
chunks in the Void), and by day the faces turned down by `GROUNDSHINE`, the sunlit ground under
it, fading up the vault: from the spawn at noon it is a pale grey cube in the blue; opaque, it hides the sky and the stars
(drawn on the far plane); the clouds of the rain hide it as the sun
(`Overcast::celestial_visibility`, toward `sky_radiance`); with the physical sky Bevy's aerial
perspective hazes it as the rest of the world, with the shaders off it fades toward the clear
colour with the distance (`OFF_HAZE`). Per frame: one uniform compared and written when it
changes.

**The stripes on the Pâle's side** (lot 3's `07_void_pale_side`): no bug of the meshing nor
of the LOD (at render 12 no group is coarser than `Dark`). The `places` harness takes the
`CameraController` off the camera; the culling of the buckets seen from behind
(`meshing::turned_away`, `SolidView`) then takes the eye at the player's group, the stand, while
the shot's camera stood 200 blocks south of it: the faces turned north of the groups between
(the risers of the terraces of the east face, as the face curves) were left out, and the sky
showed through. In the game the camera always has its controller. The harness now puts its
camera on `TURNED_AWAY_LAYER` too, so it draws every bucket.

**The band** (`vault_look::VaultSky`). Bevy's planet of 6 360 km dips its horizon a few degrees
under the camera while the globe's limb (`globe::edge_dip`: where the sphere of the globe turns
away, or its far end at `FARTHEST`) lies 30 to 60° under it. `VaultSky::at(rise, height)` keeps
lot 3's lift (`sky_lift`, how dark the sky above is) and shrinks the radius of the atmosphere's
planet (`Atmosphere::inner_radius`, `outer_radius` 100 km above it) so that its horizon lies
on the globe's limb: `planet = lift cos θ / (1 - cos θ)`, θ the limb weighed by the globe's
`presence`, never larger than Bevy's own (from y 400 to about 450 it is Bevy's own; 700 km at y 600,
350 km at y 1 200, 280 km at y 1 500, 100 km at y 4 200). `lift_the_sky` sets the radii and the
place; the horizon skirt and the globe's fade read `VaultSky::dip` in place of `sky_dip`. The
blue glow of the air now sits on the globe's limb, a thin rim, and black space above it.

**Existing worlds** (`WorldManifest::adopt_new_packs`, called by the server as it loads a world,
`server/src/init.rs`). A pack its world's experience has on (one of `builtin_experiences`, not
the custom one), installed in the data folder, and that the manifest does not list at all, on
or off, is turned on and listed, in the order the packs load. Listed, it has been seen: a pack a
player turned off (`PackEntry::enabled = false`, as the packs editor keeps it) stays off, and a
custom world keeps what its player picked. The world saves its manifest, so this happens once. A server told its packs on the command
line (`ModSource::SelectedPacks`, the network's games) adopts nothing.
A world of the full experience made before Space gets it; its chunks already generated up there
stay as saved. `ActiveFeatures::all_default()` (worlds before the manifests, a client told
nothing) now takes the packs of the built-in full experience, which a test of the experiences
already holds equal to the manifests' `default_enabled`: Space with the Abyss.

**Polish.** The minimap names the Voûte from halfway up the vault (`MinimapPlace`, rise 0.5) and
the Void above it (`minimap.vault`, `minimap.void`, en and fr), with a black swatch, never the
biome far under. `Lightning::above_clouds` (set with `ClientWeather::above_clouds`): no flash
lights the sky, the exposure or the ambient above the clouds of the vault.

**Docs.** Codex guide `space` (en, fr; module `space`; listed in `SLUGS` and the wiki's nav),
changelog fragment `changelog.d/2026-12-11-space-rising.md` for the whole wave.

**Tests.** `far_bodies`: each declared body has its far mesh, kept and not doubled, and none
without one; the mesh lies under its body's surface by the inset and faces out; it looks the same
each time. `vault_look`: up the vault the horizon of the sky lies on the globe's limb (never
under it, only sinking, the planet only shrinking, the lift unchanged); no flash lights the sky
above the clouds; below the fade the sky is Bevy's own. `globe`: its edge sinks as one climbs.
`features`: a world made before a pack of its experience gets it, a pack turned off stays off,
a custom world keeps its packs, a pack not installed is not turned on; two tests frozen on the
Abyss alone now read the full experience. `minimap`: no ground biome in the Void.

**Pictures** (`target/lot4.places`, seed 42, `e2e::places` in release; in
`target/ui-snapshots/e2e__places__snapshot_the_places_of_a_file/`). `21_spawn_day`,
`22_far_day`: the Pâle overhead at noon, a small pale grey rounded cube, from the spawn and from
2 500 blocks off. `27_spawn_night`, `28_far_night`: at midnight, its underside full as a moon
among the stars. `01_y600`, `02_y1200`, `23b_y1500_limb`, `03_y3000`: the blue rim on the
globe's limb, no black band. `23_y1500_pale`: the Pâle from the Void, grey on black.
`24_approach_600`: its north face, nothing of it loaded, craters painted; `25_approach_160`: its
loaded face. `26_top_across`, `26b_top_far`: standing on it. `07_void_pale_side`: its east face
without stripes.

**Left.** A thin dark seam still lies between the globe's edge and the rim of the air (the
globe's fade at its edge). The far mesh's craters are not the pack's. Only a body that the
client knows (a pack declares it) has a far mesh.

