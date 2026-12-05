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
