# Giants

Very large creatures, 15 to 100+ blocks, that change the world they walk through: a titan's
foot crushes the forest it lands in, a wyrm's breath sets it on fire, a behemoth's charge cuts a
road through it. This document is the design of the proof of concept on `feat/giants`: three
families, each at any size, so that the owner can judge in game which sizes read best.

The vision (fifteen giants, how they live, the lots after this one) is the study's artifact; the
concept models are drawn by `tools/assetgen/giants/`.

## Intent

The owner asked for giants that are majestic and *do* something: not a zombie scaled up, but
creatures whose presence is felt before they are seen, whose steps leave marks, and whose
fights move the land. The sizes are not settled, so the proof of concept must let anyone spawn
each family at several sizes and compare them.

Goals:

- Three families, playable: the **Cairn Titan** (a biped of stone and moss), the **Ember Wyrm**
  (a winged dragon that breathes fire), the **Stone Behemoth** (a charging quadruped).
- Any size from 8 to 128 blocks for each, the same model scaled, with spawn eggs at four sizes
  and a command for any other.
- Felt from afar: drawn and animated as far as the terrain is, footsteps that shake the camera
  and boom late (sound travels), voices heard a long way off.
- Interaction with the world: crushing under feet, fire breath that lights blocks (the fire
  then spreads by itself), a charge that bulldozes, a boulder that craters, a fallen titan that
  becomes a hill.
- Fights that work: each family has two or three attacks that read from far, a weak moment,
  a death.

Non-goals of this lot (the vision's later lots): natural spawning in the world, climbing onto a
giant and riding it, players blocked by a giant's body, more families (the worm, the walking
town, the sky whale...), taming.

Anti-goals: a giant that is only a bigger mob (it must change the land); a giant that kills the
frame rate or floods the network with block changes; giants that wreck a world without the world
allowing it.

## Approaches considered

1. **Pack kinds driven by a wasm mod** (as the Abyss creatures): no engine change for the
   kinds, but the mod API has no scale, no far view, no crushing, and its intents go through
   the engine's small-mob walker. Everything a giant needs would be new API anyway.
2. **Engine kinds with their own simulation** (chosen): three `MobKind`s that the generic mob
   physics, pushing, pathfinding and sleep skip, moved by a `giants` module of their own,
   kinematically, over the terrain's surface. A per-mob `Giant` state carries the size and
   what the giant is doing, so one kind covers every size.
3. **One kind per size** (`Titan16`, `Titan32`...): no per-mob scale, but twelve kinds, and no
   way to try a size between.

## Design

### State

`ServerMob::giant: Option<Giant>` (saved and sent, `#[serde(default)]`):

- `size: f32` — the giant's size in blocks: the height of a titan or a behemoth standing, the
  wingspan of a wyrm. The model is drawn at `size / native`, where `native` is the size of the
  model as built (`MobProps`, new `giant` field, see Content).
- `pose: GiantPose` and `poses: u8` (wrapping count of poses started): what it does, which the
  clients play as a clip (a one-shot clip restarts when `poses` changes).
- `aim: Vec3` — where its attack goes (the breath's direction, the boulder's target), for the
  clients' effects.
- Server-only (`#[serde(skip)]`): the plan (wander goal, home, the prey), cooldowns, the step
  phase.

`GiantPose` (append only, sent by index): `Idle, Walk, Roar, Stomp, Sweep, Throw, Fly, Breath,
Land, Charge, Stunned, Fall`.

The hitbox (`ServerMob::width/height/depth`) is the content's box times the scale: the body,
not the limbs. A player strikes it anywhere; a giant's reach is measured from its feet and hands,
not its centre.

### Kinds and content

`MobKind::Titan`, `MobKind::EmberWyrm`, `MobKind::Behemoth`, appended after `EtherOrb`;
`MobKind::is_giant()`. Each has its `mobs.ron` entry: health at the native size (scaled by
`(size / native)^1.5`), box, model, clips, sounds, and a new `giant: Some((native: N, ...))`
block. New `MobClip`s for the giant poses (`Roar, Stomp, Sweep, Throw, Fly, Breath, Land,
Charge, Stunned, Fall`); the clips list is in the glTF's order (the exporter sorts by name).

Eggs: an egg item names its mob (`spawned_mob`) and, new, a size (`spawned_size: Option<f32>`).
Four eggs per family (Creative tab of the eggs, colours by family): titan 16 / 32 / 64 / 100,
behemoth 12 / 24 / 48 / 80, wyrm 20 / 40 / 70 / 110 (wingspan). `/giant <titan|wyrm|behemoth>
[size]` (operators, or Creative) summons one 1.5 sizes in front of the player.

### Server: `server/src/mob/giants/`

Giants are skipped by `step_mobs`' physics, `push_mobs`, `fit_boxes_system`, pathfinding and
despawning; they sleep only when no player is within their view distance (below). The module
runs one system each world tick:

- **Ground.** The surface under a point is the top of the highest solid, non-plant column cell
  below the giant's top (cached per column per tick). A walker's feet are set at the ground
  height under its centre, eased (it never pops up a cliff in a tick); an unloaded column stops
  it. Steep ground ahead (a rise above half its size over its next stride) turns it away.
- **Steps.** A walker's gait is a phase that advances with its ground speed; at each half
  cycle a foot lands (left/right, front/back for the behemoth), at the foot's place (the family's
  foot offsets times the scale). A footfall *crushes* and *quakes*.
- **Crush** (`crush::cylinder`, `crush::boxed`): removes the blocks a body part goes through,
  those its size can break (plants, leaves, wood, glass, then soil from 24, stone from 48,
  never bedrock, containers, portals or what `boss::melt` keeps), turns grass under a foot into
  dirt and, from 40 blocks, sinks the footprint by one block (two from 80). No item drops (a
  forest's worth of logs would flood the world); at most `CRUSH_CELLS_PER_TICK` cells per tick
  for all giants together, the rest carried to the next tick. Under the world rule
  `giant_breaking` (new, on by default, Advanced rules) off, nothing is broken.
- **Quake** (`ServerToClientMessage::Quake { at, power, kind }`, `QuakeKind::{Step, Slam,
  Land, Crash, Impact}`): sent to every player within `power * QUAKE_REACH` blocks. A footfall's
  power grows with the size.
- **View.** A giant is sent to a player while its centre is within the player's horizontal
  render distance plus its size, at any height (`MobView::holds` gains this case), up to
  `GIANT_VIEW_MAX` chunks.
- **Boss bar**: a giant fighting someone shows its bar (name, size, health) to the players
  within twice its size plus 32 blocks, with the guardians' `tell`.

Families:

- **Cairn Titan** (neutral: wanders; a blow, or a player at its feet, angers it). Walks far
  (goals 80 to 300 blocks), stops to look around. Angry: **Roar** at the start; **Stomp** when
  the prey is near its feet (a raised foot, then a slam: damage and a throw within half its
  size, a crushed crater, a big quake); **Sweep** in mid range (an arm through an arc at knee
  height: what it meets is crushed, players thrown far); **Throw** at range (it tears a boulder
  out of the ground in front of it, leaving a hole, and throws it: a new projectile
  `MobKind::Boulder`, with gravity, that bursts on impact with `explosion::explode`, its power
  by the titan's size). Dies falling forward: a **Crash** quake, then its body becomes a
  *cairn*: a long mound of mossy cobblestone, stone and gravel along where it lay, with ores
  in its heart (iron, gold, diamonds by size).
- **Ember Wyrm** (hostile). Flies kinematically: circles its home high over the ground; sees a
  player within its hunting range, roars, and makes **strafing runs**: it dives to fly low past
  the prey, breathing fire (**Breath**: rays from its mouth along `aim`, a cone; the cells they
  hit catch fire, `BlockId::Fire` on top of what burns or stands, players in the cone burn and
  are hurt), then climbs and turns for the next run. Now and then **Lands** on high ground
  near the prey (a quake, a gust that throws players), bites and roars, and takes off. Under
  half health it runs more often. Dies falling out of the sky: a **Crash** that craters
  (`explode`).
- **Stone Behemoth** (territorial: a player too close, or a blow). Grazes and wanders. Angry:
  **Roar** (paws the ground), then **Charge**: runs straight at where the prey was, much
  faster than it walks, crushing everything in the box in front of its head (a road through a
  forest), throwing the players it meets high and far. A charge that meets what it cannot crush
  (stone for a small one) **stuns** it for a few seconds, its weak moment: blows hurt it twice.
  Dies on its side (a Crash quake).

Losses and rewards: experience and loot by size (iron, gold, diamonds; the wyrm drops blaze-like
fire items if they exist), the titan's cairn.

### Client

- **Scale and draw**: the model is drawn at `size / native`; a giant is never frozen, culled or
  shadowless within view (`mob/culling.rs` exempts it; its culling sphere covers its scaled
  model).
- **Clips**: a giant plays its `pose`'s clip, restarting a one-shot one when `poses` changes;
  its walk clip plays at the speed that keeps its feet planted at its size and ground speed.
- **Quake**: shakes the camera by its power and distance, plays a deep boom after the time the
  sound takes to come (distance / 343 m/s), raises a ring of dust where it struck.
- **Breath**: while a wyrm's pose is `Breath`, a stream of fire and smoke from its mouth along
  `aim`, with a flickering orange light.
- **Voices**: a giant's voice is heard as far as its size times 8 blocks.

### Performance and network budget

- Crushing is capped per tick; block changes go out with the world's usual change log.
- The clients do not play a break sound per crushed block when a quake came within the tick:
  the quake's boom stands for them.
- Giants are few (each one is a spectacle); nothing bounds their number in this lot but the
  eggs.

## Lots

1. **Engine foundation**: kinds, `Giant` state, content + eggs + `/giant`, protocol, far view,
   the walker's kinematics, steps, crush, quakes, the client's scale/culling/clips/quake. Titan
   and behemoth wander, the wyrm circles.
2. **Models and sounds**: `CairnTitan.glb`, `EmberWyrm.glb`, `StoneBehemoth.glb` in the
   rigid-part pipeline of `generate_abyss_creatures.py`, with every pose's clip; the voices,
   booms, breath and wing beats.
3. **Fights**: each family's attacks, weak moment, death, remains and loot, the boss bar, the
   rule `giant_breaking`.
4. **Spectacle and docs**: breath and dust effects, Codex page and guide, translations, changelog,
   in-game pictures (`e2e::places` stands of each family at each size).

## Left to the builder

Every tuned number (speeds, damages, reaches, cooldowns, healths, crush thresholds) is a first
guess; keep them in one place per family so the owner's play test can tune them.
