# The Abyss, under the Veil: five creatures

Spec of the second slice of the Abyss's life, from the proposal "Descendre, et revenir"
(https://claude.ai/artifact/YUJeqmzV3VCZfk3ypexiga, 2026-12-07). The owner asked: "choose the
best creatures you imagined, make them in Blender for real and implement them in the game for
real". Checked against `main` 7ab3214ee. Branch `feat/abyss-creatures`.

## Intent

The Veil and the Green Deep under it are the most beautiful places of the game and nothing lives
there. Five creatures make them worth going down to in survival: one giant to look at, one giant
to meet, one hunter, one weaver, one thing in the fog. Each changes the descent (the Abyss's
rule: the danger is falling), and each leaves something worth bringing back up.

## The five

| Pack name | En / Fr | Band | Body | Temper |
|---|---|---|---|---|
| `abyss_tortoise` | Garden Tortoise / Tortue-jardin | Green Deep, Lagoon and wide terraces | Walker | peaceful |
| `abyss_prowler` | Root Prowler / Rôdeur des racines | Green Deep, roots and bridges | Walker | hostile |
| `abyss_weaver` | Weaver / Tisserande | Green Deep, between roots | Walker | neutral |
| `abyss_snatcher` | Mist Snatcher / Happe-brume | the Veil, at night | Flyer | hostile |
| `abyss_serpent` | Veil Serpent / Fendeur | the Veil | Flyer | peaceful, befriended |

Left for later (they need engine bodies): the Grimpe (clinger), the Salamander of the Eyes
(swimmer), the Lucioles (light-emitting swarms), the Échassier, the Ermite.

## Models (Blender, `tools/assetgen/generate_abyss_creatures.py`)

Made as the precipice's creatures are: voxels sculpted with the vision's primitives
(`tools/assetgen/abyss_life/vox.py`), cut into rigid parts hanging from each other with pivots,
meshed over one palette (colours marked `*` glow), clips Attack, Idle and Walk at 24 fps, one
model unit = one block, facing -Y in Blender (+Z in glTF), origin at the bottom of the box. Each
new creature's builder and clips live in a module of its own,
`tools/assetgen/abyss_creatures/<snake_name>.py`, which the generator imports and lists in `CREATURES`
and `BOXES`. All are our own designs.

- **Garden Tortoise** (`AbyssTortoise`, voxel 1/6): about 6 long, 4.5 tall with its garden. A
  domed shell of dark umber plates with moss seams; on top a small garden: grass, two or three
  glowcaps (cyan glow), a tuft of deep blossom (pink), one young leaning tree (pale silver
  bark). Thick pillar legs, a slow heavy head with a beaked mouth and small amber eyes. Walk: a
  slow four-beat gait, the head bobbing; Idle: the head lowers to graze, the garden sways a
  little; Attack: unused but present (a head lift).
- **Root Prowler** (`AbyssProwler`, voxel 1/14): about 3.5 long with its tail, 1.1 at the
  shoulder, low and long. A heavy-chested feline-reptilian hunter, bark-brown with moss-green stripes that break its outline among
  roots, a long counterweight tail, tall ears, amber glowing eyes. Walk: a low stalking gait;
  Idle: the tail flicks, the head sweeps; Attack: a crouch then a lunge forward (the shove).
- **Weaver** (`AbyssWeaver`, voxel 1/10): legs spanning about 4 blocks, a small body. A
  harvestman-like spinner, eight very long jointed legs (each in two parts), a dark body, and an
  amber glowing abdomen like a lantern. Walk: legs stepping in alternating fours; Idle: the
  abdomen pulses (scale), the front legs test the air; Attack: the front legs rise and strike.
- **Mist Snatcher** (`AbyssSnatcher`, voxel 1/8): a ragged mass of grey-white fog about 2.5
  across, two pale-cyan glowing eyes, six trailing tendrils about 4 long (each in two or three
  parts). Walk: the tendrils trail and undulate; Idle: the mass breathes; Attack: the tendrils
  curl forward and close.
- **Veil Serpent** (`AbyssSerpent`, voxel 1/3): about 36 long, 2.5 thick. Pale blue-grey body
  with a mother-of-pearl belly, a white ragged fin ridge along its back, a long narrow head with
  small pale eyes, whisker-barbels. Made of about 14 rigid segments, each the child of the one
  ahead, so that a travelling sine wave of rotations undulates it. Walk: a slow undulation
  travelling head to tail (about 4 s a wave); Idle: slower and smaller; Attack: the head rears
  up.

The renders (`--render DIR`) of each model are kept in `target/abyss-creatures/renders/`.

## Behaviour (`gameplay.wasm`, `common::life`)

As the precipice's: pure functions of the shape, the clock and what each creature remembers
(`common::life::<kind>`), tested natively; the gameplay wires `think`, the spawns once a second
(`LOOK_TICKS`), the uses and the breaks. Under the Veil the sky is out of time but the world
clock still runs; the Veil's creatures follow the world clock.

### Garden Tortoise

- Health 80, size about (2.6, 2.2, 2.6), walk speed 0.8, drops 2-4 glowcaps.
- Lives on the Lagoon floor and the widest terraces under the Veil; at most 2 within 96 blocks
  of a player there; appears on grass, out of the player's 24-block ring.
- Grazes: wanders slowly round a home it remembers, stops for long grazes.
- A right click harvests its garden, once per world day per tortoise: one or two of glowcap,
  deep blossom, and rarely a lantern fruit. Before that, an action bar line says it has
  nothing ripe yet.
- Once a day it lays an egg (`abyss_tortoise_egg`, a small block) on grass beside it, if fewer
  than 3 eggs lie within 16 blocks. The egg breaks into an item that is food.

### Root Prowler

- Health 24, size (1.2, 1.1, 1.2), walk speed 4.5, strike 3 damage, reach 1.6,
  cooldown 30, knock back 9 (the shove off a bridge is the danger, not the bite). Drops 1-2
  `abyss_prowler_claw` and experience.
- Lives on the roots and bridges of the Green Deep; at most 1 within 64 blocks of a player;
  appears near root blocks, at least 24 blocks away.
- Prowls (wanders by its roots); sees a prey within 24 and stalks it, keeping about 8 behind it
  (behind where it looks); within 7, while the player does not face it, it pounces (attack for
  about 2 s) and backs off; a player who faces it within 10 for more than a second makes it
  back away 12 blocks.
- As built (`common::life::prowlers`): it sees within 24 and forgets past 32; it keeps to a
  point on footing 8 behind the prey's look (turned up to a radian either way, or nearer, where
  the roots give none) for 3 to 10 s, then creeps in; "faced" is within 35 degrees of the look,
  horizontally, within 10: faced, it stops where it is, and faced 20 ticks it backs off. It
  pounces for 40 ticks (2 s), then backs off 12 for up to 6 s, toward a point on footing away
  from the prey, and stalks again. Hurt, it pounces at once at the nearest prey within 16. It
  walks back to its home past 16 from it while it prowls, rests 40% of its turns of 10 s, and
  takes where it is as its home 48 away from it. Its points are chosen only where the world
  has footing (`deep::Probe`), so it never walks off a root on purpose; the engine walks
  straight where its paths find no route.
- Claws: two claws and leather make **Climbing Claws** (`abyss_climbing_claws`), an accessory
  that climbs as the ice axes do (`grants: [Climb]`).

### Weaver

- Health 30, size about (1.4, 1.0, 1.4), walk speed 2.0, strike 4 damage, reach 2.2,
  cooldown 30, knock back 2. Drops 2-4 `abyss_weaver_silk`.
- Lives between roots under the Veil; at most 1 within 80 blocks of a player.
- Remembers a home (where it appeared) and weaves an orb web by it, a cell of `abyss_web` a
  second, and rests at it. The web hangs upright across x or z between the blocks around: 8
  strands from a hub in the air, each held by the first block it meets within 11 (a root, the
  rock, a liana; never water nor a plant), rings at 3, 5.5 and 8.5 between the held strands
  next to each other. It is woven only where 3 strands at least hold, no two held ones more
  than 180 degrees apart (it spans between anchors, never a fan hanging from one side), and
  where it has 24 cells at least. Its hub is the best of those tried round the home in 6
  planes (through the home and 3 to either side, across x and across z), one a second: the
  web with the most cells with two of air on both sides (hung free, not laid on a wall). It is
  laid from the anchor of its highest strand in, then the hub, the strands, the rings from the
  inside out, each cell beside one already there: always of a piece and held, never a floating
  cell; a broken cell is mended. Up to about 150 cells.
- A player who breaks a web cell within 16 of its home, or hurts it, angers it for 30 s: it
  attacks that player; otherwise it never does.
- `abyss_web`: a see-through block that breaks a fall (`cushion`), and drops one silk. It has
  no collision and climbs (`climb: true`, the engine's climb-through block, as a ladder: it
  holds who is in it and slows a fall), and its outline stays a full block, so it is still
  aimed at and broken.
- No web is doubled: the gameplay keeps the webs planned (their hubs and planes, saved with the
  world, 256 at most). A weaver never appears within 48 of a web it knows; it appears instead
  on a root 3 to 10 blocks from the hub of such a web, and adopts a known web within 12 of its
  home if it still has a cell, rather than planning another. A record whose web is all gone is
  dropped. Silk: a material (string where the game
  takes string, if a tag allows it).

### Mist Snatcher

- Health 20, size about (1.6, 1.6, 1.6), walk speed 7 (5 was too slow for the drag, 20 blocks
  in 3 s, to keep up with the prey), no strike of its own. Drops 1-2
  `abyss_veil_jelly`.
- Lives in the Veil (y from the Veil's bottom to its top) at night only; at most 2 within 64 of
  a player who is in the Veil or within 30 blocks of it; sinks away and is removed by day.
- Hunts a prey in the Veil who holds no light in either hand (torch, lantern fruit, glowcap,
  living amber, or any item of a block that gives light): flies at it; in reach it grabs it,
  hurts it for 2, and drags it down about 20 blocks over 3 s, then lets go and flees up into
  the fog for 20 s. A player holding a light keeps it at about 8 blocks: it circles.
- As built (`common::life::snatchers`): it sees within 32, hangs 2.5 over the prey's centre and grabs
  within 2 of that point;
  the grab (2 damage, with a cry) moves the prey down by teleports, a step a think, 20 blocks
  over 60 ticks, along its own column or one 1 to 3 aside where the body fits and is free 3
  below (it pulls a prey off a ledge), stopping at the first block in the way. The engine's
  teleport stills the body, so the drag adds no fall: the prey falls only from where it is let
  go. It then flees for 400 ticks, rising 4 blocks a second to 6 under the Veil's top; it
  circles 8 off and 1.5 over a player holding a light, a turn in 15 s. It drifts in the fog
  at 1.5 blocks a second, turning back 4 from the Veil's top and bottom. Two never hold the
  same prey. By day it sinks 3 blocks a second and is removed 4 under the Veil, after 400
  ticks of day, or 96 from every player. "Light": an item whose block gives light (`content.item-light`, a new
  import of the mod API), or the lantern fruit, in the main hand or the off hand
  (`players.off-hand`, new too). It appears 20 to 40 from the player, 6 clear of any wall, at
  most 2 within 64 of a player in the Veil or within 30 of it.
- `abyss_veil_jelly`: placeable, a soft translucent pale block that breaks a fall (`cushion`).

### Veil Serpent

- Health 200, size about (3.0, 2.0, 3.0), walk speed 6, peaceful. Drops scales of its own only
  if killed: 3-5 `abyss_serpent_scale` (a material).
- One per shaft, while a player is within 200 blocks of the Veil; it swims slow wide loops
  inside the Veil round the shaft, and at dawn breaches: rises a few blocks over the Veil's
  top and dives back.
- Befriending: fed five lantern fruits by a player (right click), it trusts that player (saved).
- The catch: a player it trusts who falls through the Veil fast is caught, once per world day:
  the serpent comes under them and the gameplay sets them down, unhurt, on the nearest safe
  ground above the Veil; an action bar line says so.
- As built (`common::life::serpents`): its ring is the circle round the shaft's centre, 40 out
  to 14 from the wall, with the most room to the needles (the most their radius reaches) and the
  wall at the heights it swims, worked out once from the shape: 154 to 174 out on the test
  sites, with 9 to 28 of room. A circle that wide turns its body, which trails straight behind
  its head (the engine turns a flyer about y only), by under a degree a think, its tail some 4
  outside the circle. It swims the ring the shaft's way round (one way per site, so that the
  next serpent keeps it), to a point 10 ahead, its centre 10 to 22 under the Veil's top, a wave
  of 2 minutes. Its breach lasts 30 s from dawn: a smooth rise over 10.5 s to 12 over the top
  (its box 11 to 13 over it: the clouds the client draws rise to 6 over the top at their
  masses, and their heads billow higher, so a lower breach hides in them), 9 s along the top, and a smooth dive. Off its ring by 8 for a minute
  it is removed, and the shaft calls for another at once. The shaft calls for one once a day
  from dawn to dawn, while none is in it (counted within `REACH` of the Veil's middle) and a
  player is within 200 of the Veil's slab; it appears up the ring from that player, at the
  farthest point still within 112 of it along x and z, so that it swims past them. The engine
  stills every mob 8 chunks from every player: a serpent asleep so (120 off every player along x
  or z) is put back the same way, unseen in the fog, except during the breach. Two awake: the
  one nearest a player stays. A right click with a lantern fruit in hand feeds it (the fruit
  taken); the fifth makes it trust the player, and a trusted player's click only says so. The
  falls are watched every 4 ticks (the gameplay's `tick`): a drop of 3 to 16 between two looks
  (15 to 80 blocks a second; more is a teleport) that takes a trusted player in survival or
  adventure into the Veil by the next look, inside the shaft, catches them once a day: held
  still where they enter the Veil (teleports, which still the body, so no fall adds up) for 1.2
  s, the serpent's centre 2.6 under theirs (it swims there if within 24, else the others are
  removed and one rises there out of the fog), then set down on the nearest of the tops of the
  needles over the Veil (at least 4 over its top) out of the wyverns' guard of a nest, and the
  lip at their angle: a cell of ground (not water, a plant, a web nor a soft block) with two of
  air over it, the nearest the needle's axis within 4, from 3 over its top to 8 under; on the
  lip 1 to 24 out of the wall, within 30 of `LIP_REF`. A needle's top is open grass the player
  can walk off, where a bracket shelf of the wall is a narrow ledge over the void, so the tops
  and the lip are the safe ground. Where nothing is loaded, the player is held 2.4 s more, then
  let go. The trust (the fruits fed and the day of the last catch), the serpents' ids and the
  day the shaft called are saved. Scales: a material, as the wyvern's.


## Items and blocks (`abyss.ron`)

New: `abyss_tortoise_egg` (block and food item), `abyss_prowler_claw`, `abyss_climbing_claws`
(accessory), `abyss_web` (block), `abyss_weaver_silk`, `abyss_veil_jelly` (block),
`abyss_serpent_scale`. Textures from Pixel Perfection when it has one, drawn otherwise
(`docs/how-to/add-a-block.md`). Names in English and French. Sounds by `tools/assetgen/generate_abyss_sounds.py`
(cry1, cry2, hurt per kind).

## Proof

- Native tests of each `common::life` module: spawning bands and caps, the stalking and
  backing off, the web growing and the anger, the grab and the light, the loops and the catch.
- `just check-content`, the pack built (`just build-mods abyss`), `server/tests/abyss_pack.rs`.
- In-game pictures of each creature (`e2e::places`), and the renders of each model.
- Only the targeted tests run (owner's rule on this machine), and the goldens touched by the
  new items.
