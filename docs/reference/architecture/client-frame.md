# One client frame

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

`GameSet` (`client/src/state.rs`) orders the in-game systems of `Update`; `game_plugin`
(`client/src/game.rs`) chains them:

1. **UiMode**: is a dialog open, or is the player typing?
2. **Input**: the camera, the selected hotbar slot and the view mode of the frame.
3. **Simulation**: block interactions, then movement, predicted on the local player; a
   crossed portal sets the camera's yaw and pitch.
4. **Reconciliation**: the states received from the server are applied.
5. **Camera**: the camera is placed on the player. Its eye, 0.8 above the centre that crosses
   the portals, goes into a ceiling portal before the centre does and comes out of a ceiling
   twin after it: while the segment from the centre to the eye goes into an open portal, the
   camera is drawn through that portal, from in front of the twin (`Portals::eye_through`,
   `draw_the_eye_through_portals`), never from inside the ceiling, and given back at the start
   of the next frame, for the inputs, the aim and the shots.
6. **Meshing** (in `PostUpdate`): the chunks are drawn by groups, cubes of 2 × 2 × 2 chunks
   (32 blocks a side, `GROUP_WIDTH`, `group_of`), each one entity with a mesh of its solid
   faces, and none when it has none: a frame costs the CPU for each entity, far more than for
   each face, but the GPU culls each mesh by its box, and a small box is culled more often
   (behind the camera, under the ground: about 21 000 groups with faces at a render distance
   of 64; looking at the sky, 0.7 million vertices drawn instead of 10 with the groups of
   4 × 4 whole columns before). The liquid faces of a group are kept on the CPU and drawn with those of the
   other groups of the same 4 × 4 columns, at every height, as one entity
   (`LIQUID_GROUP_WIDTH`, `LiquidRender`, `draw_stale_liquids`): blended, each liquid mesh seen
   is a draw of its own, sorted, which cost the render thread about 1 ms a frame with a liquid
   entity per cube. A group whose chunks changed gets a new mesh, built on the async compute
   pool, which has up to 8 threads (`app::task_pool_plugin`); the groups of the same columns
   taken together are one task, lit by one `LightVolume` (the light of a group reads the
   chunks one around it and the sky through those above: it is exact for a cube as for a
   column, since no light goes 16 blocks), with a task per chunk whose faces are put together
   when one group alone is meshed. A block that lets the sky through otherwise remeshes the
   groups under it down to the first chunk of solid rock (`lit_from_above`), as does a chunk
   that arrives or leaves above them. A chunk of air, or buried in stone, is not meshed. A group
   is meshed by how far it is from the player and the twins (`Shading`, in chunks along x or z,
   2 chunks of margin outward, at most 8 groups meshed again a frame): its dark faces merge
   across their ambient occlusion from 8 chunks, its faces are lit flat from 24, and from 32
   and 64 it is meshed from its blocks downsampled 2 and 4 times along each axis (`lod.rs`: a
   coarse cell is filled when half its blocks fill theirs, with the commonest block of its top
   layer), by the same mesher, drawn 2 or 4 times larger: about 5 and 20 times fewer
   triangles, the shape of a cliff or a shaft kept. A coarser group draws its faces against a
   finer neighbour as against air (a skirt, `skirts`), so that no gap opens where its ground is
   lower, and is meshed again when a neighbour turns finer. While
   chunks arrive, a group waits until its chunks and those of the columns along its sides are
   in, from the layer under it up (`WaitingChunks`; around the player and around each twin,
   `ChunkReach::areas`), which would each mesh it again, so that a group is meshed once; a
   chunk that arrives wakes the groups waiting under it (`WaitingChunks::woken_by`); at most
   1024 groups are meshed at once, the nearest columns to the player first, and about 200 000
   vertices are shown a frame. A vertex of a liquid or a dropped block holds its normal and colour in bytes and its
   atlas tile in a `u16` (`meshing.rs`), 32 bytes in all; a vertex of the solid faces of a group
   is packed in 16 (`meshing::PACKED`, `pack_vertex`: position and UV in 14 bits a coordinate,
   the UVs of each face shifted by whole blocks to start near 0, the light bytes as they are, an
   octahedral normal), which `chunk.wgsl` unpacks under `PACKED_VERTEX` for the prepass, the
   main pass and the shadows alike (`materials.rs`, `specialize`); its `Aabb` is computed with
   the mesh (`NoAutoAabb`). The CPU culls the groups out of each view's frustum, so that a view
   lists and batches only the few thousand in it, not all of the tens of thousands of entities
   (culled on the GPU only, with `NoCpuCulling`, every view batched every one: lot T7, a frame
   up to 3.8 ms shorter facing the sky at RD 64); then the GPU culls, for the player's
   camera when it has a depth prepass (Medium and up), those behind what the frame before drew in
   front of them (`OcclusionCulling`, `shaders.rs`; Bevy's two passes, the second testing what
   the first culled against this frame's depth, so that a turn drops nothing). A section has 16-bit indices
   while its vertices fit. The solid faces of a group are split by the side they face into
   buckets, an entity each (`meshing::BUCKETS`: the six sides, and one for the faces that face
   none or sway; a side with fewer than `MIN_BUCKET_TRIANGLES` goes with these, as each entity
   costs the CPU about 14 ns a frame; 1024 since lot T7): a bucket whose group lies wholly behind its faces as the
   player's camera sees them (`turned_away`, by the group the camera is in) moves to
   `TURNED_AWAY_LAYER`, which every camera but the player's draws and the sky light shadows
   (`SolidView`, `portal_chunks_layers_system`, when the camera changes group or the reach
   changes), so that the GPU no longer reads the faces it would cull one by one, a third of
   those in view on the rim. Only those within 12 chunks of the player
   and within its own reach cast shadows in every view, and those within 12 of the twin of a
   portal it approaches and within the reach the player will have there, but not of the player
   (`Approach`, `portal/approach.rs`, which follows the approach as the
   server reckons it and keeps a twin a chunk past the widest approach), in the views of the
   portal cameras only (`ShadowRole`): culled on the CPU, they are taken out of the shadow
   cascades of every other camera once Bevy has listed them
   (`keep_twin_shadows_to_portal_cameras`, after `CheckLightVisibility`; the meshing, which sets
   the roles, runs before `CheckVisibility`: `order_the_shadows`, `world/mod.rs`), so that around a close twin, among the player's
   own chunks at a render distance past 12, their long shadows at a low sun never reach the
   player's view. Bevy 0.19 filters the casters by the layers of the light, not
   of the view, but fits the cascades to each camera: the sky light shadows layer 3 too, the
   groups only portals show, so that through a far twin the portal camera draws the shadows the
   player sees after crossing (about 0.25 ms more of GPU at High and 0.5 ms at Ultra per portal
   view showing such a twin, linear up to 3 views: +0.76 and +1.43 ms; at 960×540 on an RTX 5060
   Ti, `bench_far_twin_shadows`; nothing without), and none of
   them ever casts in every view, as it would into the player's cascades from beyond its fog.
   And a fog of the colour of the sky hides the edge of the render distance:
   its colour (`sky_fog_color`, `camera/sky_fog.rs`), tonemapped by the materials, is the
   clear colour, which is not, so that a block wholly in the fog is the sky: it is found on
   the CPU, by Newton's method, from the LUT of TonyMcMapface that Bevy keeps in the main
   world (`ToneCurve`). The groups beyond the player's own reach
   (`ChunkReach::within`, the margin included), sent only for a portal, are on layer 3, which
   only the portal cameras draw: a group is spawned on its layer, and changes layer as the
   player moves (`portal_chunks_layers_system`, which goes through the groups only when the
   player's reach changes), culled on the CPU for that frame like a new view's chunks.
   The faces of the blocks a portal lies on, sides, tops or bottoms, are not meshed.

Then the portals are drawn (`client/src/portal/`, in `PostUpdate` before `GameSet::Meshing`
and the propagation of the transforms). A portal is a box hollowed half a block into its wall (or
floor, or ceiling), drawn by its inner faces, and a glowing rim, all built in the portal's frame
(right, up, normal): deeper than the near plane of the player's camera
reaches behind the portal while its eye is in the opening, and shallow enough that the boxes of
a pair on the two faces of a wall one block thick never meet. An open portal has a camera (`camera.rs`) that stands where the
player's camera would be if the space in front of the portal went on behind its twin
(`through · camera`), with the twin's plane as its near plane (Bevy's oblique `near_clip_plane`,
`projection.rs`), so that what lies between the twin and that camera is not drawn. It draws,
before the main camera, into an image the size of the window, which the portal's surface reads
where it is on the screen (`portal.wgsl`); it is on only while its portal is in view, from the
front, and within the player's fog: a portal wholly beyond it is not drawn and its camera is off
(`beyond_fog`). A portal seen again through itself, as two facing portals are, shows its view
too, down to three levels (`PORTAL_RECURSION`): its camera of level l + 1 stands where its
camera of level l would be through the portal, the player's camera being level 0, and draws
when that one draws and sees the portal's front, in front of the twin's plane (Bevy's frustum
leaves the oblique near plane out) and within its fog. The deepest level draws first (`order`
-l). Each open portal has two images: level l draws into image l % 2 and reads, on its own
portal, the image of level l + 1, so no camera reads the image it draws (wgpu forbids it). A
portal seen through another portal shows its colour. The main camera sees layers 0 and 1 (a
portal's view of level 1); the portal cameras see 0, the local player's body in first person
(2, `BODY_LAYER`: the player sees itself through a portal, not from inside its body; in third
person the body is on 0, and the sky light shadows both), the chunks only portals show (3,
which the sky light shadows too), never the arm and the item the player sees in its own hand
(4, `VIEW_MODEL_LAYER`, the main camera's alone: `player/hand.rs`),
and two of the three layers of each portal drawn (`camera_layers`): its stand-in in its colour,
or, for the portal's own cameras, the surface showing the next level when that level draws (its
colour at the deepest level, nothing past the camera's fog). A
lone portal shows its colour. The colours and the rims are not drawn for a camera behind their
portal's plane, from where the front of a portal cannot be seen: a portal camera always stands
behind the twin, inside its box when it is within 0.12 block of its plane, where it keeps the
plain projection. Its fog ends behind the twin where the chunks the client shows around it end
(`held_reach`), but never farther than the player's own fog, which under water it keeps
(`portal_fog`). The chunks shown around a twin are counted in shells, in the order they are
sent, as they arrive and their group's mesh is shown (`portal/held.rs`, `HeldAreas`): the
whole shells in front of the twin's plane are a box of chunks, and when the twin is among
them, the player's own chunks are another; each box reaches as far as its nearest face, a
face counting as far as the view can turn to it and not at all behind the twin. The fog opens
at `FOG_GROWTH` (96 blocks a second) and closes at once (`eased_reach`), so that a view
streaming in shows fog moving back, not holes nor terrain popping in.
The top and bottom of a box count only nearer than they are to the player at most, as the
player's own fog does not count them: the twin's box as high as the player's render distance
does not count them at all, so through an approached twin wholly shown the fog is the
player's own; a box reaching the bedrock (y = 0) has no bottom.
So looking down out of a far ceiling twin, the fog ends at the bottom of the chunks sent.
Through a close twin, the player's own chunks reach
past its fog, and the portal camera gets that fog as it is: crossing does not change it. The sun, the moon and the stars, parented to the local player, are drawn a
million blocks away (`CELESTIAL_DISTANCE`), on the far plane, unfogged and never
frustum-culled, so that every camera, a portal camera far from the player too, sees them in the
same direction; under water they are hidden. With the shaders, a portal camera gets what makes
the picture (HDR, the physical sky a frame after the player's camera, the rays of light, the
depth prepass) and leaves to the player's camera what it does to the whole screen, the portals
included: tonemapping, colour grading, bloom, SMAA or TAA; it shares the environment map of
the sky made for the player's camera. That map rests on two private internals of Bevy 0.19.1
(`give_portal_cameras_the_sky` in `world/rendering/shaders.rs`): `prepare_probe_textures`
takes once, for the camera of the map, the tables of the atmosphere (LUTs) of the first camera
with an atmosphere it finds (`AtmosphereProbeTextures`), and `TextureCache::get` hands the
textures of a descriptor to the cameras in the order they ask. So a portal camera gets its
atmosphere a frame after the map is made, and tables one texel wider (`portal_atmosphere`):
otherwise the player's sky could be drawn with a portal camera's tables, the ground of the
planet over the horizon. Switched off, the sky goes from the cameras a frame after its
atmosphere (Bevy's `extract_atmosphere` otherwise keeps it extracted, its medium gone, and
panics), the map is put aside (`put_the_sky_map_aside_while_off`), and its tables are taken
from the camera's render entity (`forget_the_sky_tables_while_off`, by the private name), so
that on again Bevy takes the camera's new ones; once off, the sky is shown again only after
every camera lost its atmosphere (`settle_the_sky`), however short the switch. The name needs
Bevy's `debug` feature, which `client/Cargo.toml` asks of `bevy_utils`. A test fails once Bevy is another version
(`the_sky_rests_on_the_internals_of_bevy_0_19_1`). Its image is in 16-bit floats at every quality, which hold
the colours before tonemapping with the shaders, and after it without. It draws the god-ray
haze, a layer 640 blocks wide of its own, centred under it (`follow_cameras_with_haze`): Bevy
draws every fog volume in every view, and its shader, changed, leaves out a volume tagged as
one camera's (`one_camera_offset`) in every view whose camera does not stand within half a
block of where it says along x, y and z and look within a degree of its way, so the player's
view never changes with the portals, not even under a floor portal stacked under a ceiling
portal, whose cameras stand straight above it, and a portal camera far off sees the haze the
player will see after crossing. Cameras that stand and look alike, as those of pairs side by
side whose twins are as far apart do, share one volume (`drawn_in`, the filter on the CPU):
each would draw the other's. The CPU's test of the look is stricter than the shader's by 1e-4
of cosine (`SHARED_LOOK` against `ONE_CAMERA_LOOK`), a hundred times what the sines and cosines
of desktop GPUs are off by, so that a camera never shares a volume its shader would leave out,
at the clamp of the pitch too; with looks 0.81° to 1.15° apart, it draws two hazes instead. Each view marches its own layer, about 0.6 ms of GPU at High and
1.3 ms at Ultra at 960×540 on an RTX 5060 Ti; leaving out another camera's volume costs a view
about 15 µs (`bench_portal_haze_per_pair`). If Bevy's shader text no longer matches, the game
logs an error and a unit test fails, and the haze is as before the portal cameras drew it: the
player's camera alone, with one volume, untagged (`HazePerCamera`). Out of the layer, above or under it, a portal camera's volume is stretched to hold
it (`haze_transform`), which Bevy then draws from inside: from outside it rasterizes the faces
of the volume, which the oblique near plane on the twin clips when the twin is in the layer, and
the view had no haze. The volume's offset carries the heights of the layer, and the changed
shader marches only between them (`START_IN_THE_LAYER`); the player's volume, which is the
layer, carries none (`one_camera_offset_uncut`), and its rays are marched as before. It draws it as the player's camera
does (same steps, no jitter: the player's TAA reaches its image only through the motion of the
portal surface; at level 2 and deeper, no more steps than High), through its oblique
near plane: Bevy's `volumetric_fog.wgsl` read the start depth of a ray with the near distance
only and ended the rays of the sky on the far plane, which the oblique matrix brings near, and
`world/rendering/volumetric_fog.rs` changes those two lines in Bevy's embedded shader before it
is loaded (the same result under a plain projection). It draws no ambient occlusion: Bevy's is
noisy and left to TAA, and through a close portal it measured as a seam. The horizon skirt, a ring closed at the bottom
so that no way under the horizon misses it, is drawn around each camera (`horizon.wgsl`), and
so is the overcast dome (`overcast.wgsl`). Under the weather, a portal camera copies the fog
and the clear colour of the player's camera, overcast and flashed, and its own fog behind a far
twin closes in as the player's does (`Overcast::fog_range`); the light, the exposure, the
grading and the wet ground are the same for every view. It is a `PrecipitationView` too: the
rain, the snow and the bolts are drawn around it, so they show through the portal around the
twin, clipped by its near plane. Its drops stop under the roofs by the twin: each twin of a
portal with cameras has an occlusion map of its own, centred on its opening
(`portal/weather.rs`, `ViewOcclusion`), and whether a view draws drops and bolts is its own
(`UnderWaterView`: the player's camera by its eye, a portal camera by the medium its twin opens
into; under water, neither). A strike within the shown reach of an approached twin draws its bolt, and each view
draws only the bolts struck within the shown reach of its own eye (`drawn_from`, cut in
`lightning.wgsl`): one by a far twin shows through the portal, not over the player's horizon.
A view that stops being a `PrecipitationView` loses the bind groups of both passes
(`forget_views_no_longer_drawn`), which would otherwise go on drawing it, and so does a view
in a frame that misses one of their bindings, rather than draw with last frame's. The systems of
the weather that follow one camera (the dome, the flash, the ears of the weather sounds) take
the camera of the world that is not a portal camera.
A shot is seen flying (`portal/shot.rs`): the prediction of the local player (its bolt 0.6
block ahead of its eye) and the server's `PortalShot` for the others write a `ShotFired`, from
which a bolt and its trail are spawned, moved at `BOLT_SPEED` (100 blocks a second) to the hit
point, where the bolt bursts into eight sparks (the fox's dust particles) and both are
despawned once the trail has shrunk into it. They are unlit and alpha-blended, brighter than
the portal's colour, four times more with HDR to bloom over the physical sky. What is drawn of
the portals is `ShownPortals`: while a placed shot's bolt flies, the client map's portals with
that portal as it was drawn (or none), else `None`, the map's as they are. `sync_portals`, the
portal cameras and the meshing of the chunks read it, so a portal, its opening sound and the
hole in its wall come when its bolt lands; the simulation, on the map, has it at once.
The rim fades out within 0.3 block of its plane, where only a player passing through stands,
and from where it would be a line down the screen. The aimed block is not outlined on the face
of an open portal. The chunks are culled on the CPU, per view, so a portal camera turned on
draws them from its first frame.

The sky follows the world clock (`ClientTime`): the sun and the moon turn around the player
(`celestial.rs`), and the clear colour and the fog go from `SKY_COLOR` at noon to a warm
colour at sunrise and sunset and a dark blue at night (`sky_color`, `camera/underwater.rs`;
the fog, `sky_fog_color`, shows as that colour once tonemapped);
under water the fog keeps the colour of the water. The clouds (`world/clouds/`) are cells of
12 × 12 blocks, 4 high, at y = 192, each with a density after a noise that repeats every 256
cells and has the same seed in every world, so that all the players of a server see the same clouds
with nothing sent. They drift east at half a block a second, from the clock, by the
`Transform` of their entity, so that culling and sorting see where they are; their mesh holds
the outer faces of a disk of cells around the camera, twice the render distance wide and at
most 1024 blocks, and is built again only when the camera enters another cell of the pattern;
it also holds a disk around the twin of each portal the player approaches (`Approach::twins`,
`quads_around`, each disk meshed on its own window, the faces of the cells two disks share
once), so that the clouds a portal camera shows there are those the player sees after
crossing.
Each face carries the densities of the two cells it lies between, and the shader shows it when
the threshold of the weather lies between them, so the clouds thicken without a new mesh;
under a clear sky the mesh holds only the cells full then, about a seventh of the faces, and is
built with the others as soon as the sky clouds over.
`clouds.wgsl` draws them unlit, tinted by the hour and by the side of each face, at 0.8
opacity and fading out at the edge; a child entity first writes their depth alone, so that
only the nearest face of a cloud is coloured and its opacity is the same from below, above
and inside. The player chooses Fancy, Fast (one flat layer) or Off in the Video tab
(`CloudStyle`, saved in `video.ron` with the render distance).
The seas of clouds of the veils (`world/clouds/veil.rs`) are drawn with the same material and
its depth-first child, one mesh per well with a veil, built only when `WorldSkyWells` changes:
cells of 4 blocks over the squares of the well lowered under the veil's bottom and those within
`SPREAD` (6) squares of them (hidden in the rock there, it meets the walls with no gap of sky:
one sample per square misses the air beside a wall), tops stepping
by 2 within 6 blocks of its top, sides down to a lower neighbour or to the bottom, a flat
underside. The `Transform` of a sea is the middle of its well, its mesh laid out around it, so
that culling and sorting see where it is. Its uniforms (`veil_uniforms_system`) take the tint of
the sky clouds, brightened by `cloud_brightness` under the physical sky, at
0.96 opacity, fading out over the last tenth of the render distance; the clouds of the sky
leave them alone (`VeilDrawing`). A camera inside a sea keeps the sky's fog: its clouds part
around the player's camera instead, in a bubble that only shows where it meets them
(`VeilParams::bubble`, `unparted` in `veil.wgsl`), which the portals' views see where it is.
A veil with a `flock` has that many birds, at most `Veil::MOST_BIRDS` (256: the server cuts a
mod's number in `ask_veil`, the client again in `flight_of`, as a step is quadratic in the
birds) (`world/flock.rs`): one entity per flock, its birds
dark V of two triangles drawn by one mesh whose positions are rewritten each frame. They fly as
boids (apart, aligned, together): one ball, drawn toward its own middle and wheeling around it,
one way then the other, while the ball roams in a slow loop over the covered cells
(`Flight::roaming`). They steer clear of an uncovered column within 10 blocks (the wall, a
needle), turn from the edge ahead, and slide along an edge rather than stepping out of a
covered cell, 20 to 110 blocks over the veil's top (`Flock::step`, pure and seeded). A flock
starts in the covered cell nearest a point at most 80 blocks from the camera toward that middle,
is despawned while the camera is over 256 blocks from the box it flies in, and spawned again
from its seed when it comes back.

A day lasts 20 minutes; a new world starts 75 s after sunrise (`NEW_WORLD_TIME`). The sun and the moon go round on a path that leans 30° from the
vertical, so they are never right overhead; `celestial.rs` draws them, and the stars, with
`CelestialMaterial` (`celestial.wgsl`) on the far plane: a square sun reddening near the
horizon, a square moon of 16 × 16 pixels that waxes and wanes over 8 days, and stars that turn
with the sky and show at night. The shaders (`world/rendering/shaders.rs`) are chosen in the Video
tab, Off, Low, Medium, High (the default) or Ultra (`ShaderQuality`, saved in `video.ron`), and
applied in game at once by inserting and removing Bevy's components on the camera and the
light of the sky: a physical sky (Bevy's atmosphere, in an HDR target, with an exposure that
follows the sun, bloom and colour grading), SMAA or TAA, water reflecting the screen
(`EFFECT_SSR` in `chunk.wgsl`), rays of light through a haze over the ground, ambient occlusion
in screen space and longer, sharper shadows. `bench_shaders` measures what each costs on the
GPU. The end-to-end tests draw without them unless a test asks (`Options::shaders`).

The weather the server tells (`ClientWeather`, `world/weather.rs`) is two levels, rain and
thunder, from 0 to 1, that ease towards it: each follows the smoothstep of a ramp that moves
linearly, 20 s from one end to the other, so that a storm rolls in and out gently and a
change turned back midway does not jump. A player who joins gets them at once, and they go
back to clear when the world is left. The debug overlay (F3) shows them. The wetness of the world is the client's
own too: it rises while drops fall, 40 s to soaked, and dries in 2 minutes.

Every effect reads these levels through its own curve, the sky leading the drops. The overcast
(`world/rendering/overcast.rs`) is `smoothstep(0, 0.5, rain)`, and a storm level darkens it
further. It greys and thickens the clouds, hides the sun, the moon and the stars, dims the sun,
turns the environment light down for a grey ambient light, lowers the saturation and closes the
fog in, never nearer than 48 blocks. What the shaders know of the weather is one storage buffer,
`WeatherShading` (`weather.wgsl`): the greys of the overcast at the horizon and the zenith, the
wind and how far it has carried what falls (summed on the CPU, `WindDrift`), the levels, the
wetness and the lightning, bound at 107 to every material that shows the sky (the chunks, for
their fog and the water's reflection, the horizon skirt and the overcast dome) and written in
place when it changes, so that no chunk's bind group is made again. The
dome is drawn on the far plane over the physical sky; without the shaders, the clear colour
and the fog take the same grey.

The rain and the snow (`world/precipitation/`) have no mesh and no entity: a render pass of
their own, in `Core3d` after the TAA and before the bloom and the tonemapping, builds every
drop, flake, splash and sheet of far rain from the vertex index and the time, and tests the
depth of the world by hand. Drawn before the TAA, thin blended streaks without motion vectors
would be smeared away. The climate map (`world/rendering/climate.rs`) tells each column's rain,
snow or nothing, from its biome, and the snow line turns rain to snow. The occlusion map
(`occlusion.rs`) is a 144 × 144 texture of the 9 × 9 chunk columns around the eye holding the
height at which what falls stops (any block but air and the decorations, water at its
surface), scanned again when chunks come and go and the same frame a block changes; a chunk
column not scanned yet, after a jump or in a new world, stops everything. The rain
rings the water in `chunk.wgsl`'s `water_normal`, in every preset that draws its waves.

The same pass draws the particles that float in the air of the biomes (`BiomeLook::particles`,
`motes.rs`): fireflies, pollen, leaves and petals falling, sand and snow blown over the ground,
spores, ash. At most a thousand, of one kind at a time, in a box around the eye of the player's
camera only; as many as the share of the columns around that have them (`BiomeAir`), eased, so
that they come and go a few at a time. They fly over the ground under the crowns of the trees, a
second occlusion map that the leaves do not stop (`OcclusionMap::under_leaves`), made and kept only
while there are some. How each kind looks and moves is `mote_of` in `precipitation.wgsl`; none is
drawn with the Effects off.

In High and Ultra (`ShaderFeatures::wet`) the world gets wet; elsewhere the wetness reaches the
shaders as 0 and every wet term is skipped. The chunks bind the occlusion map at 108, so that
`chunk.wgsl` wets only the faces the rain reaches, and each block texture has a surface
(`WetSurface`, in the texture table) saying how much it darkens, how glossy it turns and
whether puddles gather on it. The sheen and the puddles reflect `sky_radiance`, not the world:
the ground is drawn before the frame the water's reflection reads.

A `LightningStrike` becomes a `Strike` (`world/lightning/`). Its bolt is grown from the seed by
a small PRNG of our own (`bolt.rs`), so every client draws the same, and flashes in two or
three strokes over half a second. A second pass after the TAA (`render.rs`, `lightning.wgsl`)
draws its channels, held in a storage buffer, as ribbons facing the camera, added to the frame
far brighter than white for the bloom; a strike beyond the render distance draws no bolt, only
its flash in the clouds, which fades out by 1,500 blocks, where the thunder is no longer heard.
The flash reaches the shaders through `WeatherShading` (the struck block and the direction of
the flash in the clouds) and lights the sky, the clouds and the faces open to it, and the
ambient light and the exposure jump with it. The strikes are aged in `PreUpdate`, before every
system that reads the flash.

The sounds of the weather (`audio/weather.rs`) play on their own Weather volume. The thunder
of a strike is delayed by its distance at 340 blocks a second, cracks within 48 blocks and
rumbles farther, and is not attenuated by Bevy's spatial sound, which would silence a strike
100 blocks away: its emitter is kept 2 blocks from the ears toward the strike, its volume set by
hand. Three loops, the rain in the open, the rain drumming on a roof and the wind, play all
along, their volumes following the weather, the share of rain and snow around, and how open the
player stands, found by rays read against the occlusion map; under water they are muffled.

A block may be heard by a loop (`ambience: "waterfall"`, `sounds/waterfall.ogg`). The meshing
counts such blocks per chunk and their centre where it reads the block ids (`AmbientBlocks`,
by a table of `BlockLooks`), and each group meshed replaces its sources in `AmbienceSources`,
which drops those of an unloaded chunk (`audio/ambience.rs`). Up to 4 loops play, on the
Effects volume, at the nearest sources within 64 blocks (`loops_to_play`), louder the nearer
and the more blocks, the loops of one sound softened together so that their sum is no louder
than the loudest of them (no clipping); a loop follows its sound to the next source rather than starting again,
fades in and out, and is kept 2 blocks from the ears toward its source, as the thunder.

The ambience of the biomes around the camera (`BiomeLook::ambience`) is a bed, a loop without a
place, on the Weather volume (`play_biome_beds`): as loud as the share of the columns around that
have it and as the player stands in the open, it fades into the next one as the biome or, for the
two loops of `"day|night"`, the hour changes.

The network is polled in `PreUpdate`, every frame, and the inputs are uploaded in
`FixedUpdate`. A message of chunks of 4 KiB or more is decoded on the compute pool, and the
messages are applied in the order they came (`DecodingChunkMessages`), about 1024 chunks a
frame at most.

The client has one plugin per domain, registered by `game_plugin`: `camera`, `input`, `mob`,
`network`, `player`, `portal`, `ui::hud` and `world`. The player's camera is the one with a
`CameraController`. The menus have their own plugin
(`ui::menus::menu_plugin`), and so do the sounds (`audio::audio_plugin`), heard in the menus
too. The gameplay sends messages (`BlockChanged`, `LocalPlayerMoved`, `PortalOpened`) that
`audio` turns into sounds, a portal that opens and a passing through one included, from files
of other sounds; the sound files in `assets/sounds/` are made by `tools/assetgen/generate_sounds.py`, and
mastered by family by `tools/assetgen/sound_master.py` (`just audio-lint` checks them). Each
creature has its voice (`audio/creatures.rs`): a `CreatureVoice` on each mob drawn times its
cries, and follows the actions the server sends: a hostile that starts to `Chase` is heard
approaching, again every few seconds while it hunts, and one that starts to `Attack` strikes;
`MobHurt` carries the kind, for its own hurt. The sounds of the later features (`audio/cues.rs`, files by
`tools/assetgen/generate_feature_sounds.py`) are read from what the server already sends, nothing
added to the protocol: the armour worn and the bow drawn of each player (put on, taken off, or
gone in a hurt: broken), the arrows that vanish (in flight near a player or a creature: a hit;
stuck near a player: picked up), `ItemPickedUp::orb`, the level, `TradeUpdated` (an offer left
that goes down was taken), a click on a disabled offer or enchantment (refused), `Mob::in_love`,
`Mob::tamed`, `Mob::born` (first seen in its first two seconds), a mob's feet going into water
after a second out of it, and the resources of the HUD (`JustEarned`, `NearBoss`,
a `Credits` spawned: the victory in a game). Each is rate-limited; the stings play on the Music
volume, the screens' on the Interface one, the first-step hints none. The music (`audio/music.rs`) is made by
`tools/assetgen/generate_music.py` into `assets/music/`: a `MusicScheduler` plays one piece at a time,
with minutes of silence between them, chosen for the mood of the moment it starts in (the title
in the menus, the day, the night, the underground below y 50). It fades a piece out early only
when the kind of moment changes: leaving the menus, or a boss fight, which later code asks for
with `MusicMoodOverride(Some(MusicMood::Boss))`. It plays on the Music volume. The sheep
model, `assets/models/animated/Sheep.glb`, is built in Blender by `tools/assetgen/generate_sheep.py`, and
those of the other animals by `tools/assetgen/generate_animals.py`. `GameState`
goes from `Menu` to `PreGameLoading` (connection and textures) to `Game`.
