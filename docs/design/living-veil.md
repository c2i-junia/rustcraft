# The living Veil

The Veil is the sea of clouds a worldgen lays in its sky well (`SkyWell::veil`): in the Abyss,
the white floor of the shaft at y −40, under which the Hanging Woods hang. It was a mesh of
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
- Under the sea, a darker deck from y −66 down, through which the depths show as "windows" in
  the valleys at night (a faint teal glow), never as true holes: the Hanging Woods are beyond
  the 128-block vertical view.
- The mean top stays at −40 (no breathing): the ledges and the foot of the Vire keep a reliable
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

## Lots

1. The pass: noise, field, envelope, volume, light, contact on the depth, fog; the mesh of boxes
   is gone; tests.
2. The motion fine-tuned (gyre, flow map, tongues) and the plumes under the waterfalls.
3. The light fine-tuned: shadows of the rock, bounce, night windows, overcast, lightning.
4. The cost: measured on the GPU (`BENCH_GPU`), steps by quality, half resolution if needed.
5. The seams: the white inside the sea (`in_veil`) following the clouds' height, the
   waterfalls, the e2e views of the Abyss (`data/content/abyss/mod/places.txt`).
