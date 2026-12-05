# The Skyway ("La Haute Voie")

A race of the official network that strings together every move of the mobility overhaul
(`docs/design/mobility.md`). It is a variant of The Maze, which climbs into the sky.

Concept artifact, with the concept art: https://claude.ai/artifact/NvL75QQSjpE1bmGGrrVTdU. On
2026-12-05 the owner approved it as drawn, with every recommendation it made.

## Why

The eight lots of mobility are on main, but nothing on the official network lets players try
them. The Maze turns every move off, because its courses are made for a plain jump. The Skyway
is where the moves are the point: each section teaches one move, and the last asks for all of
them at once.

## Decisions

- **A variant of The Maze with its own game.** It keeps The Maze's race: a race against the
  clock, three checkpoints, gates that put out the last of a race of three or more, the medals
  (Ember, gold, silver, bronze), and each runner racing another's best ghost.
  - It is its own pack and game id, `data/network/skyway` / `skyway`, so that it has its own
    portal, queue, rewards and records.
  - Its ghosts and records are its own: the courses are named `skyway-00`, … . A Skyway time
    is never compared with a Maze time.
  - The race bookkeeping is shared with The Maze rather than copied, where that can be done
    without changing The Maze. The Maze's tests (`server/tests/course_pack.rs`, the native tests
    of `data/network/course/mod`) stay green.
- **Four sections, one move each.** Each section has a normal line, in its colour, and an expert
  line, in purple (`purple_concrete`), as in The Maze.
  1. **La Piste** (lime): the body. Low bars to slide under, gaps only a slide-jump clears,
     two-block walls to mantle, and a high step where a roll saves time.
  2. **La Cheminée** (yellow): vertical, about 30 blocks.
     - A chimney climbed by wall kicks, two per touch of the ground.
     - Above it, an ice wall for the ice axes, with resting ledges on the normal line.
     - Stamina is the hidden clock of the section.
  3. **Les Îles crochets** (orange): floating islets.
     - An iron ring hangs under each islet, lit by a lantern, as a grapple target.
     - Bounce mushrooms between the islets.
     - A zipline down to checkpoint 3.
  4. **Le Grand Vol** (red): a jump off the last spire, wings open.
     - Braziers' thermals give the flaps back.
     - Rings of ember blocks mark the best line. They are optional and only for show.
     - A golden finish platform.
- **The kit grows at each checkpoint.** Wings from the start would fly over the whole course.
  The move rules (`/gamerule`) also hold for the whole world, while the runners are in different
  sections. Items solve both problems:

  | Section | Body moves | Ice axes (2) | Chain grapple | Ember Wings (worn) |
  |---|---|---|---|---|
  | 1 La Piste | yes | – | – | – |
  | 2 La Cheminée | yes | given | – | – |
  | 3 Les Îles crochets | yes | yes | given | – |
  | 4 Le Grand Vol | yes | yes | yes | given |

  - A fall takes the runner back to its last checkpoint with that checkpoint's kit, its flaps
    recharged and its stamina full.
  - The body moves (sliding, mantling, wall kicks, rolls) are always allowed, and so are the
    bounce mushrooms and ziplines.
  - `blinking` (the runes) is off: the ether step would cut almost everything short.
  - The game's other rules are The Maze's: no fight, hunger, mobs, drops or fall damage, and
    adventure mode.
- **Handmade modules assembled by a seed.**
  - The Maze's generator checks each jump against a sprinting jump, which cannot judge a grapple
    or a flight.
  - Each section has three handmade variants, kept as saved maps (`maps/*.ron`, as The Descent's
    rooms).
  - The month's seed assembles one variant of each section into the month's course (81
    combinations).
- **A reference run per module.**
  - The movement simulation is deterministic, so a scripted input sequence replays identically.
  - A server test replays one run per module, the normal line and the expert line. This proves
    the module can be finished.
  - The expert run's time gives the Ember medal. The other medals are derived from it as in The
    Maze.
- **No wind rivers in v1.** The world's seed places them, and the network's maps have none. A
  mod would need a way to lay one; that is a v2 finale.
- **The École de l'Élan**: a free training path, with no clock, on The Maze's islet in the lobby.
  It has one station per move, each with its sign and an easy target, next to the Skyway's
  portal.

## Lots

The lots run one at a time on `feat/skyway`, and the branch is rebased onto main after each lot.

1. **The game.**
   - The pack (`common`, `gameplay`, `worldgen`) and the shared race bookkeeping.
   - The rules, and the kit per checkpoint (given on arrival, restored on a fall).
   - A section title at each checkpoint.
   - A first, simple course: one module per section, playable end to end.
   - The hub catalogue entry and the lang.
   - A server test that plays a round, like `course_pack.rs`.
2. **The modules.**
   - Three handmade modules per section, as saved maps, each with a normal and an expert line.
   - The assembly by the month's seed and the fall zones.
   - The props: anchor rings, lanterns, mushrooms, pre-strung ziplines, ice walls, braziers and
     ember rings.
3. **The reference runs.**
   - One scripted run per module and line, replayed by a server test.
   - The medal times derived from them.
4. **The lobby and the docs.**
   - The Skyway's portal on The Maze's islet, and the École de l'Élan.
   - A Codex guide, the wiki, `docs/MINIGAMES.md`, the CHANGELOG, and the lang (en/fr).

## As built

### Lot 1

- **The shared race.** The Maze's race bookkeeping moved into the kit, as
  `rustcraft_minigame_kit::race`. It holds the runs, gates, medals, ghosts, ranking, clock,
  action bar and side panel. A course gives it its geometry through the `Track` trait:
  checkpoint zones, falls, respawns, starts, medals and its ghost course. `Race::tick` returns the
  `Moment`s of the tick (`Reached`, `Fell`), and the game adds its own reaction. The Maze shows
  its checkpoint title on them; the Skyway gives the kit and the section title. The Maze plays
  as before: `course_pack.rs` and The Maze's common tests are unchanged and green. The medal and
  result lang keys stay `course.*`, and both games share them.
- **Modules as saved maps.** `common` builds each module as a saved map (`maps/<section>-<variant>.ron`,
  e.g. `piste-0`), checked against its file by a test (`UPDATE_MAPS=1` rewrites them).
  - Each module is 9 blocks wide, centred on z = 4.
  - Each has two marks: `start`, where the runner arrives, and `checkpoint`, the centre of the pad
    at its end.
  - `Course::new(variants)` lines the modules up east of the gold start: each `start` mark goes
    against the east edge of the pad before it.
  - `Course::layout()` is the mixed-radix index of the variants (`VARIANTS`, all `[1, 1, 1, 1]`
    for now). It names the ghosts and records (`skyway-00`, ...).
  - Lot 2 adds variants by adding builders, bumping `VARIANTS`, and picking `variants` from the
    month's seed in `gameplay`.
  - The gameplay lays the modules with the kit's `Arena` at setup and again on `reset`.
- **Where things are.** These are the default course's positions, checked by `skyway_pack.rs`.
  - The gold start's feet are at (10.5, 65, 0.5).
  - The checkpoints' feet are at (48.5, 67), (65.5, 103) and (136.5, 103).
  - The finish's feet are at (182.5, 109).
  - The fall line under a section is 4 blocks below the lower of its module and its pad. It is
    y 60 at the start, then 62, 88, 98 and 98.
- **The kit.**
  - `common::kit(checkpoint)` lists the pieces; `gameplay` gives them after clearing the
    inventory.
  - The ice axes go to slot 0 and the off hand, the grapple to slot 1, and the wings are worn.
  - The tool of the section is selected.
  - A fall or a respawn gives the kit of the checkpoint again.
  - The teleport back resets the whole `MovementState`, so the flaps are recharged and the
    climbing stamina is full with no API of its own.
  - `item_drops` off does not stop a throw. So each tick the gameplay takes back, with
    `count_item`/`take_item`, any piece of a checkpoint the runner has not reached.
- **API additions.**
  - `players::set_slot` takes slot 36, `players::OFF_HAND_SLOT`, for the off hand.
  - `world::string_zipline(a, b)` strings a cable between two posts. It returns true once the
    cable is there, now or already, and needs both chunks loaded. The gameplay tries it once a
    second until it holds, and the world keeps it after.
  - The kit's `Host` gained `count_item`, `take_item` and `string_zipline`.
  - None of these change the network protocol.
- **Provisional numbers.** The medals are 75 / 100 / 140 / 200 s and the time limit is 8 min,
  until lot 3's reference runs.
- **Open points.**
  - The slide keeps the standing collision box. A bar 2 blocks above the floor cannot force a
    slide, and a walker passes under it too. The Piste's bars only reward the slide's speed.
  - The Grand Vol's glide and the bounce up to the high islet are built with margin from the
    physics numbers. They are not proven by a run until lot 3.
  - The live hub's catalogue is in its database, so an admin must add `skyway` there. A tenth
    game also shifts the featured week of the example catalogue's seasons after the first.
  - The lobby has no portal for the Skyway yet (lot 4), and the Skyway has no whims.

### Lot 2

- **The modules.** `common::modules` builds twelve modules, three per section, each a saved
  map (`maps/<section>-<variant>.ron`, checked equal to its builder by a test; `UPDATE_MAPS=1`
  rewrites them).
  - Each module is 13 blocks wide (z 0 to 12). The normal line runs on rows 5 to 7, in the
    section's colour; the expert line on rows 9 to 11, in `purple_concrete`. Both leave a fork
    at the module's start and meet again before its checkpoint, so the expert line rejoins the
    same pad.
  - Each module lists its **features**, `Module::feats`, as `(Line, Feat)`: every gap, mantle,
    drop, chimney, ice face, swing, bounce, launch, zipline, glide, brazier and ring, with its
    cells. The native tests check each feature against the physics and the blocks around it,
    and lot 3's reference runs can read them.
  - The lines are the same length on x: the expert line is shorter in time, with fewer
    resting places, longer jumps and fewer flaps, not in distance.
  - The modules below are listed as name (`maps` file): length on x, rise from start to
    checkpoint, then each line's moves in order. A gap is a count of empty columns.

  | Module | Length, rise | Normal line | Expert line |
  |---|---|---|---|
  | `piste-hurdles` (piste-0) | 48, 0 | long jump 4, mantle 2, long jump 4, mantle 2, high step down 4 (roll) | mantle 2, six long jumps of 4 across 2-wide pillars |
  | `piste-terraces` (piste-1) | 51, +2 | mantle 2, long jump 4, mantle 2, long jump 4, mantle 2, high step 4 | three sprint jumps of 2 into walls 2 higher (a mantle in the air), two long jumps 4, high step 4 |
  | `piste-chute` (piste-2) | 48, +2 | three mantles 2, high step 4, two long jumps 4 | three mantles 2, a slab chute of 8 down 4, a gap of 5 only a slide's long jump down the chute clears |
  | `cheminee-flue` (cheminee-0) | 19, +30 | chimney to 12 (ledges 4, 8), ice 9, ice 9 | chimney to 15 (ledges 5, 10), ice 15 |
  | `cheminee-icefall` (cheminee-1) | 17, +30 | ice 10, ice 10, chimney 20 → 30 (ledges 24, 27) | ice 16, chimney 16 → 30 (ledges 21, 26) |
  | `cheminee-steps` (cheminee-2) | 24, +30 | chimney to 8 (ledge 4), ice 8, chimney 16 → 24 (ledge 20), ice 6 | chimney to 10 (ledge 5), ice 18, mantle 2 |
  | `iles-swings` (iles-0) | 68, 0 | swing (rope 7.8), bounce (fall 8) up 16 to the high islet, zipline 32 across and 6 down | bounce (fall 7), swing (rope 9.4) to the high islet |
  | `iles-bounces` (iles-1) | 77, −6 | two bounces (fall 8) up 12, swing (rope 7.2), zipline 32 across and 8 down | a deep bounce (fall 14) up 18, one long swing (rope 11.5) |
  | `iles-archipelago` (iles-2) | 87, 0 | three swings (rope 6.4), bounce (fall 8) up 16, zipline 32 across and 6 down | a long swing (rope 14.6) over an islet, a swing, the bounce |
  | `vol-spire` (vol-0) | 44, +4 | spire of ice 8 + 8, glide 35 across and 12 down, no flap, over a brazier, two rings | purple spire of ice 9, glide 36 across and 5 down with 2 flaps |
  | `vol-thermals` (vol-1) | 72, 0 | chimney to 18 (ledges 10, 14), glide 61 across and 12 down over three braziers, two rings | chimney of one step of 5, glide 61 across and 5 down with 2 flaps |
  | `vol-canyon` (vol-2) | 58, +2 | ice 12 + 6, glide 49 across and 16 down a canyon, over a brazier, two rings | a jump onto a mushroom at the start, its bounce a launch, glide 51 across and 2 up with 1 flap |

  - Every Îles module ends the same way: both lines meet on a high islet with the top post, a
    landing islet 32 blocks on holds the bottom post on a pillar of 2, then the pad. The
    zipline, strung by the gameplay at the start of each round, ends at checkpoint 3, as the
    design asks; the expert line's swings and bounces land on the high islet too.
  - The props are plain blocks of the game: anchors are `iron_block` under the islets with a
    `hanging_lantern`, mushrooms are `bounce_mushroom_cap` on its stem, the posts are
    `zipline_post`, ice faces are `ice`, chimneys are `basalt`, braziers are lit `campfire`s,
    rings are `ember_heart` blocks around the glide's line, and the chute is `hewn_stone_slab`.
  - **No low bars.** The slide keeps the standing collision box (lot 1, open points), so a bar
    cannot ask for a slide. The Piste asks for the slide through its long jump instead: every gap
    of 4 is one column wider than a sprinting jump clears.
- **The physics** the modules are checked against are in `common::physics`: a copy of the
  game's numbers (`docs/design/mobility.md`) and the margins the modules are built with.

  | Move | Game's number | Margin built with |
  |---|---|---|
  | Jump | gravity 30, speed up 8.66 (apex 1.25) | a gap counts 0.8 of the jump's reach |
  | Sprint | 6.5 blocks/s | clears a gap of 3 |
  | Slide, long jump | start ×1.05, friction 0.25 v + 0.3, downhill 14 × slope, top 16; long jump ×1.1, top 13 | clears a gap of 4; a chute counts 0.75 of its speed-up (8 down 4: 9.6 → 10.6 blocks/s, a gap of 5) |
  | Mantle | climbs 1.6 over the feet | a jump into a wall of 2 leaves 0.2 |
  | Wall kick | 9 up (1.35 blocks), 2 per touch of the ground | a chimney's step is at most 5 (a jump, two kicks and a mantle, less 0.5) |
  | High step | a fall over 3 hurts | a drop of 4, rolled |
  | Ice axes | 20 blocks straight up on a whole stamina | a normal face is at most 12, an expert face 18 |
  | Grapple | 18 from the eyes (1.7 over the feet) | an anchor is at most 15 away |
  | Bounce | 14 + 0.5 per block fallen, 24 at most | its top leaves 1.5 over the landing |
  | Zipline | 48 tie to tie, tie 0.9 up the post | 32 |
  | Glide | 10 blocks a block looking at the horizon, 3 flaps | 6 a block, a flap counted 3 blocks |
  | Thermal | a campfire's heat rises 24 | a glide passes 2 to 20 over a brazier |

- **The course of the month.**
  - `Course::layout()` is the index of the variants in base 3, the first section the lowest
    digit: `layout = piste + 3·cheminee + 9·iles + 27·vol`, 0 to 80. It names the records and
    the ghosts, `skyway-00` to `skyway-80`, and `Course::of_layout` gives the course back.
  - `month_of(unix_secs)` counts the months since 1970-01, and `layout_of_month(month)` is a
    splitmix64 of `month + 0x5C1A7A11`, modulo 81: the same course on every server for a
    month. December 2026 is `skyway-53`, January 2027 `skyway-12`, February `skyway-33`, March
    `skyway-74`. A test checks that two months in a row never repeat a course.
  - The gameplay lays the month's course at setup, from the WASI wall clock.
  - **`/skyway`** (operators): with no argument, the course and its modules; `/skyway N` or
    `/skyway month` changes it, between two rounds only. The old modules are cleared (their
    placements forgotten, their loaded cells set to air), the new ones placed, the zipline strung
    again at the next round, and the race's bests of the old course let go, so the ghosts and
    records go to the new course's id.
  - A test assembles all 81 courses: each one is continuous (every `start` mark against the pad
    before it), each module holds its checkpoint, each fall line is under its section, and the
    largest modules of each section together stay within a tick's fill of the world (131 072
    cells), which `Arena::clear` needs.
- **Fall zones.** As in lot 1, the fall line under a section is 4 blocks below the lower of its
  module and its pad, so a fall anywhere in a section takes the runner back to its checkpoint.
  For `skyway-00` they are y 60, 60, 80, 90 and 90; for `skyway-80`, 60, 62, 82, 92 and 92.
- **Where things are**, checked by `skyway_pack.rs`. Feet positions, x and y, on z 0.5.

  | Course | Start | Checkpoint 1 | Checkpoint 2 | Checkpoint 3 | Finish | Zipline |
  |---|---|---|---|---|---|---|
  | `skyway-00` | 10.5, 65 | 61.5, 65 | 82.5, 95 | 152.5, 95 | 198.5, 99 | (118, 103) → (150, 97) |
  | `skyway-80` | 10.5, 65 | 61.5, 67 | 87.5, 97 | 176.5, 97 | 236.5, 99 | (142, 105) → (174, 99) |

- **API additions**, all in the kit; no change of the mod API or the network protocol.
  - `Host::forget_map(placement)` forgets a placed saved map (`maps::forget`), so that its cells
    are no longer put back when their chunks reload.
  - `Arena::clear(host)` forgets the arena's map and fills its box with air, in slabs of at most
    32 768 cells, returning the cells filled.
  - `Race::forget_bests(ctx)` lets go of the bests and ghosts the race holds for its course.
- **What lot 3 needs.**
  - The features of each module (`common::modules::build(section, variant).feats`) give each
    line's moves and cells, from which a scripted run is written.
  - The physics constants above, and the start, checkpoints, falls and zipline of a course
    from `Course::of_layout(n)` (`checkpoint`, `fall_y`, `zipline`, and the `Track` methods).
  - `/skyway N` lays any course in a server test between two rounds.
- **Open points.**
  - The modules are proven by the static checks of the physics only, not by a run: lot 3's
    reference runs are their proof, and may ask for a few blocks moved.
  - The medals and the time limit are still lot 1's provisional ones (75 / 100 / 140 / 200 s,
    8 min); a course of the Îles is now much longer than lot 1's.
  - The course of the month is chosen at the game's setup: a server that runs into the next
    month keeps the last month's course until it restarts or an operator writes
    `/skyway month`.
  - A zipline whose posts' chunks are unloaded when `/skyway` clears its module may stay drawn:
    the server cuts a cable only when a loaded post is broken.
  - A ghost loading when the course changes is dropped and not let go of.
  - The grapple's reel is never asked for: every anchor is reached by a swing.
  - `common::physics` is a copy of the game's numbers: when the game's change, these follow.
