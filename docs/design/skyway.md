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
