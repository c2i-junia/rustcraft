# The living Veil

The Veil is the sea of clouds a worldgen lays in its sky well (`SkyWell::veil`): in the Abyss,
the white floor of the shaft at y −30 (−40 until 2026-12-07), under which the Hanging Woods hang. It was a mesh of
4×4-block boxes on the block grid, unlit and opaque, whose faces fought with the rock's
(z-fighting, `clouds/veil.rs` before this work). This replaces it with a volume of clouds drawn
by a pass of its own, after the concept "Le Voile" (artifact, 2026-12-03) and the art direction
"the slow gyre".

## What the player sees

- A stratocumulus sea: masses 120–180 blocks across, valleys 25–30 blocks deep between them,
  cauliflower heads (billowing noise raised to a power, eroded by 3D Worley noise near the eye).
- It turns slowly around the well: one turn of the masses in about 7 minutes, the heads rolling
  faster near the middle than at the walls (a flow map with two phases).
- Tongues of mist rise against the walls and the needles (from a map of the distance to the
  rock at the Veil's height), and plumes under the waterfalls (lot 2).
- Lit by the sun or the moon of the hour: light scattered through the thickness of the clouds
  (three octaves of multiple scattering, a two-lobed phase, the "powder" darkening of the
  edges), the shadows of the rim and the needles on the sea (marched through the heights of the
  rock), a warm light thrown back by the lit walls, the overcast's grey in bad weather.
- Under the sea, an underside as shaped as its top: on the veil's bottom (y −90) under the
  masses, up to 8 blocks higher under the valleys, and lobes up to 14 blocks deep hanging from
  it, which turn with the gyre (`under_at`). Seen from under it, it is grey and lit through the
  clouds: brighter where they are thin over it, on the flanks of the lobes more than under
  them. The clouds stay at least `LEAST_DEPTH` (30) blocks thick from their base down to their
  underside, and are denser (`CORE`) past their eroded faces, so that nothing shows through
  them, from over them nor from under them: no hole (the owner, 2026-12-07; they were 9 thick
  under the valleys, and showed the sky). The depths glow faintly through the bottom of the
  valleys at night.
- Under the sea, out of time and weather (the owner, 2026-12-07): a camera under the veil
  (`world/under_veil.rs`, `UnderVeil`, eased from the veil's top down to its bottom) sees the
  sky's light of a clear noon whatever the hour (`sky_tick`) and no weather (`ClientWeather::
  open`: no overcast, rain, snow, wetness, thunder nor flash); the server strikes nothing under
  a veil (`under_a_veil`). The veil hides all that is over it from all that is under it, so the
  light follows the camera, not each place.
- A force field: the clouds part around the player, in a bubble around the camera (18 blocks
  across and 27 high, its ragged edge swirling slowly) that only shows where
  it meets them (`VeilParams::bubble`, `unparted`). Nothing parts while the player is away from
  the clouds; going through, they see a soft wall of clouds a few blocks off, never a white-out.
  The shade map reads the same clouds, so a little sun comes through under the player.
- Nothing follows where the eye is but softly: a step of the march is lit as the tops near
  them, and as the underside deep in the clouds and when looked up at under their top
  (`DEEP_FROM`, `DEEP_ALL`), whether the eye is under, in or over them. It was a switch on the
  eye (under the underside or not), and the whole sea turned from grey to the sky's blue as
  the eye rose over its underside. The haze of the sky, the erosion of the underside and the
  rays of light under the sea fade in and out over a few blocks of the eye's height. There is
  no fog inside the sea any more: it was a switch (`in_veil`), and one block made the whole view
  flip from the sea to a white wall.
- The mean top stays at −30 (no breathing): the ledges and the foot of the Vire keep a reliable
  height. The heads rise up to ~30 blocks over it, the valleys sink ~19 under it.
- Soft, not voxel: the Veil is the one thing of the world that is not made of blocks. The sky's
  clouds stay voxel.
- The same for every player: everything moves with the world clock (`ClientTime`).

## How it is drawn

- **A pass of its own** in Bevy's `Core3d` schedule, after the opaque pass and the sky
  (`render_sky`), before the transparent pass: one full-screen triangle per well with a veil,
  for every camera whose depth is readable (the player's and the portals'). It reads the depth
  of the opaque world, finds where the ray enters the envelope of the clouds (large steps over a
  height field), then integrates 16–32 small steps up to the rock, and blends its colour over
  the frame (premultiplied). It writes no depth: no face, no z-fighting, a soft contact with the
  rock. The transparent world (water, waterfalls) is drawn after it, over it.
- **Two tiling noise textures** made on the CPU once: 256² RGBA (Perlin fbm, inverted Worley,
  low-frequency Perlin, blue-ish noise) and 32³ (3D Worley, the erosion).
- **A field per well**, built when the wells change, from the well's surfaces (`SkyWell`): RGBA8
  over the well at 2 blocks a texel: where the sea is (the cells under the veil's bottom and
  around, smoothed), the distance to the rock at the Veil's height, and the height of the rock
  for the shadows.
- **The light** comes from the clock (`sky_rotation`, `sun_height`) and the colours of the sea of
  before (`cloud_tint`, the overcast grey), so that it matches the sky clouds in every quality.
- **The fog of distance** of the chunks (`DistanceFog`) is applied to the clouds too, so that
  rock and clouds fade into the same air.
- The quality of the shaders sets the number of steps (Off and Low fewer, Ultra the most).
- **The light under it** (`docs/rfcs/abyss-depths.md`, lot 7): once a frame, before the
  views, the sea whose field holds the camera draws its shade map (128², `shade_map` in
  `veil.wgsl`): over each column, how thick its clouds are along the light from the veil's
  bottom up (12 steps of the same clouds, `cloud_density`, without the erosion), and the shade of
  the rock at its top (`rock_shadow`). The chunks under the veil (`chunk.wgsl`, `veil_sun`) follow
  the light up to the veil's bottom, read the map there, and keep that much of Bevy's direct
  sun: all of it under the valleys, a part under the masses, an even part at night, plus a
  light the clouds throw down. Under the veil, the light of the sky Bevy gives (the
  atmosphere's blue, from its environment map) keeps its luminance but takes the colour of the
  light under the clouds (`VeilShading::tint`, `under_tint`: the sun's colour softened by half
  toward white and warmed, golden in the evening, grey under the overcast), more on the tops
  than on the sides; the sun's patches take it too. The water under the veil is a deep teal
  (`VEIL_WATER`), darkens what lies under it to teal, reflects the underside of the
  clouds in place of the sky, and its glint is as dim as under the thickest clouds
  (`SHADE_LEAST`). Under the veil Bevy reads no shadow map (`shaded_by_the_veil` clears the
  mesh's shadow receiver flag): the chunk reads it once itself, so the veil's light costs no
  second read. The pass of the sea marches the eye's rays under the veil through the same map
  (`shafts`, High and Ultra): the haze scatters only the light above the even part, rays of
  light under the gaps. From under the veil its clouds show their underside (`underside`):
  grey, brighter where the map says they are thin, shaded by its lobes. Off with the shaders off
  or the shadows off: no map, no shade, no rays.

## Lots

1. The pass: noise, field, envelope, volume, light, contact on the depth, fog; the mesh of boxes
   is gone; tests.
2. The motion fine-tuned (gyre, flow map, tongues) and the plumes under the waterfalls.
3. The light fine-tuned: shadows of the rock, bounce, night windows, overcast, lightning.
4. The cost: measured on the GPU (`BENCH_GPU`), steps by quality, half resolution if needed.
5. The seams: the waterfalls, the e2e views of the Abyss (`assets/content/abyss/mod/places.txt`).
