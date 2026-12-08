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

## Models (Blender, `scripts/generate_abyss_creatures.py`)

Made as the precipice's creatures are: voxels sculpted with the vision's primitives
(`scripts/abyss_life/vox.py`), cut into rigid parts hanging from each other with pivots,
meshed over one palette (colours marked `*` glow), clips Attack, Idle and Walk at 24 fps, one
model unit = one block, facing -Y in Blender (+Z in glTF), origin at the bottom of the box. Each
new creature's builder and clips live in a module of its own,
`scripts/abyss_creatures/<snake_name>.py`, which the generator imports and lists in `CREATURES`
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
- `abyss_web`: a see-through block that breaks a fall (`cushion`), slows who walks through it
  if the engine has such a block, and drops one silk. Silk: a material (string where the game
  takes string, if a tag allows it).

### Mist Snatcher

- Health 20, size about (1.6, 1.6, 1.6), walk speed 5, no strike of its own. Drops 1-2
  `abyss_veil_jelly`.
- Lives in the Veil (y from the Veil's bottom to its top) at night only; at most 2 within 64 of
  a player who is in the Veil or within 30 blocks of it; sinks away and is removed by day.
- Hunts a prey in the Veil who holds no light in either hand (torch, lantern fruit, glowcap,
  living amber, or any item of a block that gives light): flies at it; in reach it grabs it,
  hurts it for 2, and drags it down about 20 blocks over 3 s, then lets go and flees up into
  the fog for 20 s. A player holding a light keeps it at about 8 blocks: it circles.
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

## Items and blocks (`abyss.ron`)

New: `abyss_tortoise_egg` (block and food item), `abyss_prowler_claw`, `abyss_climbing_claws`
(accessory), `abyss_web` (block), `abyss_weaver_silk`, `abyss_veil_jelly` (block),
`abyss_serpent_scale`. Textures from Pixel Perfection when it has one, drawn otherwise
(`docs/TEXTURES.md`). Names in English and French. Sounds by `scripts/generate_abyss_sounds.py`
(cry1, cry2, hurt per kind).

## Proof

- Native tests of each `common::life` module: spawning bands and caps, the stalking and
  backing off, the web growing and the anger, the grab and the light, the loops and the catch.
- `just check-content`, the pack built (`just build-mods abyss`), `server/tests/abyss_pack.rs`.
- In-game pictures of each creature (`e2e::places`), and the renders of each model.
- Only the targeted tests run (owner's rule on this machine), and the goldens touched by the
  new items.
