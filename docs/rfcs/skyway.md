# The Skyway ("La Haute Voie")

**Status:** all four lots are built (2026-12-05), on `feat/skyway`; see "As built".

A race of the official network that strings together every move of the mobility overhaul
(`docs/rfcs/mobility.md`). It is a variant of The Maze, which climbs into the sky.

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
  - It is its own pack and game id, `games/skyway` / `skyway`, so that it has its own
    portal, queue, rewards and records.
  - Its ghosts and records are its own: the courses are named `skyway-00`, … . A Skyway time
    is never compared with a Maze time.
  - The race bookkeeping is shared with The Maze rather than copied, where that can be done
    without changing The Maze. The Maze's tests (`server/tests/course_pack.rs`, the native tests
    of `games/course/mod`) stay green.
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
    Since the accessories (`accessories.md`, lot A4), all of it is worn (`players::equip`): the
    ice axes in a passive slot, the grapple in the active slot, the wings on the back; no tool is
    selected. Since lot A6, the kit and the accessories of the body (`common::body`) are lent as
    one loadout, the accessory slots locked (`common::loadout`, `players::lock_accessories`).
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
  - The lobby has no portal for the Skyway yet (lot 4).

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
  | `iles-swings` (iles-0) | 68, 0 | swing (rope 7.8), bounce (fall 8) up 16 to the high islet, zipline 33 across and 8 down | bounce (fall 7), swing (rope 9.4) to the high islet |
  | `iles-bounces` (iles-1) | 77, −6 | two bounces (fall 8) up 12, swing (rope 7.2), zipline 33 across and 10 down | a deep bounce (fall 14) up 18, one long swing (rope 11.5) |
  | `iles-archipelago` (iles-2) | 87, 0 | three swings (rope 6.4), bounce (fall 8) up 16, zipline 33 across and 8 down | a long swing (rope 14.6) over an islet, a swing, the bounce |
  | `vol-spire` (vol-0) | 44, +4 | spire of ice 8 + 8, glide 35 across and 12 down, no flap, over a brazier, two rings | purple spire of ice 9, glide 36 across and 5 down with 2 flaps |
  | `vol-thermals` (vol-1) | 72, 0 | chimney to 18 (ledges 10, 14), glide 61 across and 12 down over three braziers, two rings | chimney of one step of 5, glide 61 across and 5 down with 2 flaps |
  | `vol-canyon` (vol-2) | 58, +2 | ice 12 + 6, glide 49 across and 16 down a canyon, over a brazier, two rings | a jump onto a mushroom at the start, its bounce a launch, glide 51 across and 2 up with 1 flap |

  - Every Îles module ends the same way: both lines meet on a high islet with the top post on a
    mast of 3, one column from its east end, the cable over the head of a player on that last
    column, who catches it from under it; a landing islet 33 blocks on holds the bottom post on
    a pillar of 2, then the pad. The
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
  game's numbers (`docs/rfcs/mobility.md`) and the margins the modules are built with.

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
  - The grapple's pull is never asked for: every anchor is reached by a swing.
  - `common::physics` is a copy of the game's numbers: when the game's change, these follow.

### Lot 3

- **The reference runs.** `games/skyway/runs/<module>.ron` holds two scripted runs per
  module, `normal` and `expert`: 24 runs. `server/tests/skyway_runs.rs` replays them.
  - A run is a list of steps, `(ticks: N, keys: "W R", look: (yaw, pitch), slot: S, on: "block")`.
    Each step holds its keys for N inputs of 16 ms: `W`/`S`/`A`/`D` move, `R` sprints, `J` jumps
    (its press opens the wings in the air, or flaps), `C` sneaks (a slide out of a sprint), `U`
    uses (the grapple, or a catch of the zipline). Since lot A4 of the accessories, `V` is the
    key of the accessory, which throws the grapple, and `U` only catches the zipline. `look` (yaw 0 east along the course, 90
    toward the expert rows, pitch up) and `slot` hold from that step on. `on` is a block the
    runner must touch at the step's end.
  - The test lays the module alone in an empty world, strings its zipline, and gives the runner
    its section's kit (the axes in hand and off hand, the grapple in slot 1, the wings worn;
    since lot A4, all of it worn in the accessory slots, the axes leaving room for three of the
    four body accessories, without the knee pads).
    The runner starts standing on the `start` mark, looking east. Each input goes through
    `simulate_player_actions`, as the server plays a client's. The run's time is the number of
    inputs until the feet are in the checkpoint's zone (`Pad::zone_holds`). A fall under the
    section's fall line, or running out of inputs first, fails the run.
  - Every expert run touches `purple_concrete` at two steps at least, checked by the test.
  - **To re-record** after a module or the physics changed:
    1. Mend the run with `SKYWAY_TRACE=<module>` (each input's feet, speed and state) and
       `SKYWAY_ONLY=<module>` (that module alone, nothing written).
    2. Run `UPDATE_RUNS=1 cargo test -p server --test it skyway_runs::`. It writes
       `games/skyway/mod/common/src/runs.rs`: each module's times and the FNV-1a
       fingerprint of its map.
    - Without `UPDATE_RUNS`, the test fails when the file it would write differs.
    - The native test `each_module_keeps_the_map_its_runs_were_recorded_on` of `common` fails
      when a builder changes a module without new runs.
- **Module changes: none.** All 24 runs reach their checkpoint on the lot 2 maps as they are.
  - A few lines are tight. Lots of later changes to a module may need its runs re-recorded:
    - The chimney jumps must leave from 1.41 blocks past the chimney's wall to clear its lintel.
    - The zipline catches must strafe past the post's collision box.
    - `vol-2`'s normal glide passes beside its first ring, along the canyon wall: through the
      ring, the ring's bars stop the glider.
- **The times**, in inputs of 16 ms and seconds, from the `start` mark to the checkpoint's zone.

  | Module | Normal | Expert | Faster |
  |---|---|---|---|
  | `piste-0` | 440 (7.04 s) | 434 (6.94 s) | expert |
  | `piste-1` | 471 (7.54 s) | 525 (8.40 s) | normal |
  | `piste-2` | 442 (7.07 s) | 445 (7.12 s) | normal |
  | `cheminee-0` | 897 (14.35 s) | 975 (15.60 s) | normal |
  | `cheminee-1` | 860 (13.76 s) | 973 (15.57 s) | normal |
  | `cheminee-2` | 830 (13.28 s) | 980 (15.68 s) | normal |
  | `iles-0` | 618 (9.89 s) | 576 (9.22 s) | expert |
  | `iles-1` | 788 (12.61 s) | 493 (7.89 s) | expert |
  | `iles-2` | 821 (13.14 s) | 744 (11.90 s) | expert |
  | `vol-0` | 757 (12.11 s) | 620 (9.92 s) | expert |
  | `vol-1` | 798 (12.77 s) | 661 (10.58 s) | expert |
  | `vol-2` | 908 (14.53 s) | 503 (8.05 s) | expert |

  - The Cheminée's expert lines are slower than its normal ones: the axes climb at 2 blocks/s
    on both lines, and the expert's single long face is no faster than kicks between ledges.
    The same holds for `piste-1` and, by a hair, `piste-2`.
  - The wall kicks stay at 2 per touch of the ground, with the axes too, so no kick chain
    shortens a chimney.
- **The medals** (`common::medals`), per course, as The Maze derives them.
  - **N** is the course's normal time: the sum of its modules' normal runs, plus the
    transitions. **E** is its best time: the faster of the two runs of each module, plus the
    transitions.
  - The transitions are sprints. 3 blocks (29 inputs) go from the centre of the start to the
    first `start` mark. 3.8 blocks (37 inputs) go at each checkpoint, from its zone's edge to
    the next `start` mark. That makes 140 inputs, 2.24 s.
  - The Maze's ideal times are computed, and its ember is 1.15 of them. The Skyway's are
    played runs, so the ember is E itself, and the other factors are The Maze's over 1.15. Each
    time is rounded up to 500 ms:

    | Medal | Time |
    |---|---|
    | Ember | E |
    | Gold | E × 1.45 / 1.15 |
    | Silver | N × 1.4 / 1.15 |
    | Bronze | N × 2 / 1.15 |

  - Over the 81 courses, N is 44.6 to 51.8 s, E 38.4 to 46.6 s, and the ember 38.5 to 47 s.
    A native test checks every course: its medals strictly in order, multiples of 500, the
    ember right at E, silver over N, and twice the bronze within the time limit.
  - **The time limit** is 10 minutes for every course (`TIME_LIMIT_SECS`; The Maze has 5), 4
    until 2026-12-10: too short for those who learn the course.
    The slowest bronze is 90.5 s.
  - Examples:

    | Course | Modules | N | E | Ember | Gold | Silver | Bronze |
    |---|---|---|---|---|---|---|---|
    | `skyway-53` (December 2026) | piste-2, cheminee-2, iles-2, vol-1 | 48.50 s | 45.07 s | 45.5 s | 57 s | 59.5 s | 84.5 s |
    | `skyway-12` (January 2027) | piste-0, cheminee-1, iles-1, vol-0 | 47.76 s | 40.75 s | 41 s | 51.5 s | 58.5 s | 83.5 s |
    | `skyway-00` | piste-0, cheminee-0, iles-0, vol-0 | 45.63 s | 42.67 s | 43 s | 54 s | 56 s | 79.5 s |
    | `skyway-40` | all variant 1 | 48.91 s | 42.00 s | 42 s | 53 s | 60 s | 85.5 s |
    | `skyway-80` | all variant 2 | 50.26 s | 42.54 s | 43 s | 54 s | 61.5 s | 87.5 s |

- **The course of the month at each round.**
  - Each round starts on the month's course (`common::round_layout`), laid in `on_start`
    before the race starts if the month changed. A server that runs into a new month changes
    its course at its next round.
  - `/skyway N` forces a course. It stays round after round until `/skyway month` or a
    restart. The flag (`forced`) is kept across a reload.
  - A native test checks the choice. `skyway_pack.rs` checks that a forced course stays for the
    next round and that `/skyway month` lays the month's, which the next round keeps. The
    server tests cannot move the WASI clock to a new month.
- **Open points.**
  - Ember asks for the faster line of each module, which is the normal one in the Cheminée and
    in the Piste's `piste-1` and `piste-2`. Should the expert chimneys get faster (shorter
    faces, a kick ledge), so that purple always pays?
  - `vol-2`'s rings sit on the natural glide line, and their bars stop a glider. The normal run
    goes around the first ring. Should the rings be moved aside or made bar-free?
  - The intro of the first round of a new month flies over the old course: the new one is laid
    as the round starts, after the intro.

### Lot 4

- **Lot 3's open points.**
  - **Faster expert lines.** The modules changed, not the physics.
    - La Cheminée's expert lines climb a *flue*, `Feat::Flue`: a chimney with no ledge, 18
      high, climbed by kicks off its walls with the ice axes. The axes cling to any wall, and a
      jump while clinging kicks 9 up and 7.5 away. In a 2-wide chimney, `J`, back 16 inputs,
      `J`, forward 16 inputs climbs about 5 blocks/s. Each expert line has less ice than its
      normal line, and its face is shorter (12, 12, 10).
    - `piste-1`'s expert line takes three sprint jumps up its terraces, then two long jumps of 4.
      `piste-2`'s slides down its chute into a gap of 6 two lower.
    - Each module's expert run is now faster than its normal run: `skyway_runs.rs` fails
      otherwise. The native test asks La Piste's and La Cheminée's to be at least a second faster.
      `piste-2` misses that by a hair (0.94 s), because turning to its pad at speed is slow.
    - The medals take the expert runs (`reference_ms`), not the faster line of each module.
  - **Rings.** The ember rings are flat halos of 5 by 5 lying under the glide's line, not
    vertical rings round it. The native test checks that every glide over a halo keeps its feet
    a block above it. `vol-2`'s normal run now glides straight down the canyon (884 inputs, was
    908).
  - **The intro.** The kit calls `Game::on_intro` as a round's intro begins, before its first
    shot; the Skyway lays the month's course there. `on_start` still lays it, for a round with no
    intro, and does nothing when it is already laid. The kit's test checks the call and its
    order; the server tests cannot move the WASI clock to a new month.
- **The times**, in inputs of 16 ms, normal / expert: `piste-0` 440 / 434, `piste-1` 471 / 395
  (−1.22 s), `piste-2` 442 / 383 (−0.94 s), `cheminee-0` 897 / 749 (−2.37 s), `cheminee-1`
  860 / 727 (−2.13 s), `cheminee-2` 830 / 729 (−1.62 s), `iles-0` 618 / 576, `iles-1` 788 / 493,
  `iles-2` 821 / 744, `vol-0` 757 / 620, `vol-1` 798 / 661, `vol-2` 884 / 503.
- **The medals.** Over the 81 courses, N is 44.6 to 51.4 s, E 35.9 to 43.7 s, the ember 36 to
  44 s, and the slowest bronze 89.5 s.

  | Course | N | E | Ember | Gold | Silver | Bronze |
  |---|---|---|---|---|---|---|
  | `skyway-53` (December 2026) | 48.50 s | 42.51 s | 43 s | 54 s | 59.5 s | 84.5 s |
  | `skyway-12` (January 2027) | 47.76 s | 38.62 s | 39 s | 49 s | 58.5 s | 83.5 s |
  | `skyway-00` | 45.63 s | 40.30 s | 40.5 s | 51 s | 56 s | 79.5 s |
  | `skyway-40` | 48.91 s | 38.66 s | 39 s | 49 s | 60 s | 85.5 s |
  | `skyway-80` | 49.87 s | 39.98 s | 40 s | 50.5 s | 61 s | 87 s |

- **The lobby** (`games/lobby/mod/common/src/ecole.rs`).
  - **The gate.** The Skyway has no islet of its own, so its portal is a `Gate`. It is a frame
    of the islets' make (`frame`, now by colour), magenta with an ember film, on The Maze's islet
    beside The Maze's frame. There is a walk of six blocks between the two frames. It has its own
    small plaza and title. Its zone, film and "near" line work as an islet's. `/play skyway`, the
    side panel and the queue's lines know it (`game_name`).
  - **The terrace.** The Maze's islet grows a terrace to its right: a capsule of radius 13 round
    across 14 to 28, cut straight at along −6, clear of the flights of its pads. `Column::at`
    gives its cells to The Maze's islet even past the angle of its slot.
  - **The École de l'Élan** is behind the gate, along a path with no clock. It has nine
    stations, each with its sign (`lobby.ecole.<station>`, a hint under it, en/fr) and a gold
    block to reach:
    - slide-jump: a trench of four, two deep;
    - mantle: a wall of two;
    - roll: a drop of five off the belvedere;
    - wall kick: a chimney of four, two wide;
    - ice axes: a wall of ice six high;
    - grapple: an iron anchor over a trench of five;
    - bounce: a mushroom up onto the belvedere;
    - zipline: from the belvedere down to the path, strung by the gameplay;
    - glide: a small tower of six, its lane down the path kept open to a gold ring.
  - **The gear.** The stations of the ice axes, the grapple and the wings hand them, each once.
    The lobby gives nothing else. So a player who leaves the École (back on the ground), or walks
    into a portal, has its inventory emptied. A fall off the École puts the player back at its
    door, not at the spawn. The trenches have floors. The tower's back and the ice wall's back
    have parapets over the void. Every target stands two blocks or more within the terrace.
  - **The quota.** `dress` already filled most of a tick's quota of 128 messages, so the
    École's ten signs are set the next tick (`dress_ecole`).
  - **Tests.** The native tests of the lobby check:
    - the gate, its walk, its zone apart from every other;
    - each station's structure, its target, sign and lang keys;
    - the gear boxes;
    - the zipline's line;
    - the glide's lane;
    - reachability from the spawn;
    - that nothing of the École stands off the terrace.

    `session.rs`'s `the_skyway_gate_queues_and_the_ecole_hands_its_gear_and_takes_it_back` checks
    in a real server:
    - the gate's film and title, and the ten signs with their keys;
    - the axes, the grapple and the wings handed;
    - a fall back to the door;
    - the gear taken back on the plaza;
    - the gate queuing `skyway`.
- **Docs.**
  - The Codex guide `assets/codex/guides/skyway.{en,fr}.md`, listed in `shared/src/codex/guides.rs`
    and in the wiki's nav (`/guides/skyway`, rendered from the export like every guide; the wiki
    has no page per mini-game).
  - The Skyway's section in `docs/MINIGAMES.md`: the pack, the modules and the runs, the month,
    the medals, and how an admin adds `skyway` to the live hub's catalogue.
- **Open points.**
  - `piste-2`'s expert line is 0.94 s faster, just under the second asked.
  - The École's moves are checked by their structure against the physics' numbers, not by
    replayed runs as the Skyway's modules are.
  - A glide or a bounce steered off the terrace falls into the clouds. The École puts the
    player back at its door, but the fall is not prevented.
  - The live hub still needs its admin to publish `skyway` in its catalogue (`docs/MINIGAMES.md`).
  - The Hall of Records has no plinth for the Skyway (`HALL_GAMES`).

## Fix: the islets' zipline caught standing (2026-12-06)

- **The bug.** The top post of the Îles' zipline stood on the floor of the high islet's last
  column: its cable was tied 1.9 over the feet of a player there, 1.05 under the head, and the
  part of it a body may hang from (0.8 past the post) was 1.85 or more from the hands (1.6 at
  most). A right click on the islet caught nothing; only a jump into the void beside the post,
  use held, caught it, as the reference runs did.
- **The fix.** The top post tops a mast of 3 one column from the islet's east end: the cable is
  tied 2.9 over the feet, and it runs over the head of a player on the last column, who catches
  it from under it, as the Codex says of every zipline. The cable is 33 across and 8 (`iles-1`:
  10) down.
- **Tests.** The physics test checks each zipline is caught from a cell by its top mast (reach,
  over the head, body free); `skyway_runs::the_zipline_of_the_islets_is_caught_standing_under_it`
  catches it with one press of use through the game's movement, the hand empty or holding the
  grapple. Both failed on the old maps.
- **The times.** The runs are unchanged; each Îles expert run is one input faster (`iles-0` 618 /
  575, `iles-1` 787 / 492, `iles-2` 821 / 743). No course's medals change.

## Grapple v2 and the advanced route (2026-12-09)

The owner found the chain grapple hard to control and asked for a study, then for its
recommendations built, Les Îles crochets made fun on the new grapple, and a second, far longer
route of twelve checkpoints or more using every move of the game. The grapple's own design is
`docs/rfcs/grapple.md`.

### Les Îles crochets on the new grapple

The new grapple lifts on the hook, swings at once off a ledge with the run-up, keeps the speed of
a fall, pulls onto ledges (hold V) and lets go on Jump. The three modules are rebuilt around
those verbs, each still with a normal and an expert line and the zipline down to the checkpoint:

- `iles-0`, the volley: a swing over the void to a long islet, a swing off its end, and at the
  top of it a hook on an anchor over the high islet, pulled up to. The expert line drops onto a
  mushroom, hooks a high anchor at the top of the bounce and flies from that swing onto the high
  islet, slowing down along an apron.
- `iles-1`, the bounces: a mushroom up to an islet, a pull up its cliff onto an iron lip six
  blocks higher, a swing down to the merge. The expert line drops far onto a mushroom, hooks at
  the top of the bounce, hooks a second anchor at the top of that swing and lets go over its
  strip.
- `iles-2`, the archipelago: anchors hooked one from the top of the swing on the other,
  without a touch of the ground, then a mushroom up to the high islet. The expert line swings
  on a long chain to a far anchor and flies from that swing onto its strip.

New moves the physics tests check (`common/src/tests.rs`), each against the game's numbers:

| Feat | What it checks |
|---|---|
| `Rehook { from, anchor }` | the next anchor is within reach from the top of the swing on `from`, the ray free |
| `Vault { from, lip }` | a pull from the floor to an iron lip too high for a mantle, the lip lit |
| `Catch { from, cap, anchor }` | a drop onto a mushroom, and the anchor within reach at the top of the bounce |
| `ZipHook { top, bottom, anchor, to }` | from some point of a zipline's cable, the anchor within reach up and ahead, and the swing able to carry the rider to `to` |

A zipline's landing check accepts a cable whose end hangs over another cable (caught in the
air), or a `ZipHook` leaving from it.

### The advanced route

- **The choice.** The waiting room's option `route` (`Route`, `skyway.option.route`): Classic,
  the month's course, or Advanced. The advanced route is laid once at setup in a lane of its own
  north of the classic course (`ADVANCED_START`, z −24) and never changes; its records and
  ghosts are `skyway-advanced`; a round of it lasts 40 minutes at most (20
  until 2026-12-10).
- **The stages.** Thirteen modules (`common/src/advanced/<name>.rs`, `maps/adv-<nn>-<name>.ron`),
  one per section, twelve light blue checkpoints and the gold finish. Each `Stage` names its
  colour, its loadout (locked in the accessory slots, given again on a fall), the pieces its line
  `needs`, and the key of its gear line, shown under its title at the checkpoint before it.
- **The runs.** `runs/adv-<nn>-<name>.ron` as the classic runs, with `kit` and `needs`:
  `skyway_runs.rs` replays the normal run again without each piece it needs and expects a fall,
  so no stage can be run without the gear it is about. A stage has an expert line in purple only
  where a shortcut is worth it; the expert run then touches purple at two steps at least and is
  faster.

| # | Stage | Colour | Gear | The moves |
|---|---|---|---|---|
| 1 | Les Haies | lime | the body | long jumps, mantles, a chimney of kicks, a roll, a chute into a long jump |
| 2 | Les Ressorts | yellow | spring soles | steps and towers only a sprung jump reaches, a hurdle, sprung mantles |
| 3 | Les Rafales | cyan | gust anklet | gaps for no jump, walls for no mantle, a side kick, a kick back, a saved drop, a geyser |
| 4 | La Ruée | orange | dash bracer, anklet | dashes over gaps, into cliffs and a mantle, a slalom aslant, a dash off a geyser's top |
| 5 | Les Crochets | red | chain grapple, anklet | every verb of the grapple: a pull onto a lip, a slingshot, four anchors in a chain, a swing steered aside, a swing let out low |
| 6 | La Paroi | white | ice axe | a face, a traverse over the void, a leap caught in the air, a flue, a face under a roof |
| 7 | Les Fusées | pink | rocket boots, anklet | far hops on the thrust, walls climbed into a mantle, a gap past the fuel |
| 8 | Le Soufflet | light gray | gust bellows, anklet | a wall a gust down climbs, gaps a gust back crosses, a stair, a wind tunnel, a well |
| 9 | La Plongée | blue | down cape, anvil heels | floats over voids, a curtain to drop under, needles slammed, a bounce floated on |
| 10 | La Lumière | gray | light tether | a great arc, a pull up 22 blocks, a light caught in a fall, a slingshot, two lights in a chain |
| 11 | Les Tyroliennes | brown | chain grapple, anklet | three ziplines down the sky, the next caught in the air, a swing at the bottom |
| 12 | L'Envol | magenta | ember wings, rocket boots | a glide, a hearth of campfires, windows of ember, mushrooms into a last glide |
| 13 | La Couronne | green | all of it | long jumps, kicks, a grapple chain into an air jump, a pull, a zipline, a glide through a crown of ember |

- **The times.** Each stage's runs (inputs of 16 ms), the stages with no expert line counting
  their normal run for both:

| # | Stage | Normal | Expert |
|---|---|---|---|
| 1 | Les Haies | 7.98 s | 7.60 s |
| 2 | Les Ressorts | 20.85 s | 17.04 s |
| 3 | Les Rafales | 19.57 s | 17.63 s |
| 4 | La Ruée | 19.07 s | 16.85 s |
| 5 | Les Crochets | 20.59 s | — |
| 6 | La Paroi | 14.08 s | 9.78 s |
| 7 | Les Fusées | 20.58 s | 16.22 s |
| 8 | Le Soufflet | 20.27 s | 16.05 s |
| 9 | La Plongée | 24.05 s | 18.93 s |
| 10 | La Lumière | 23.65 s | — |
| 11 | Les Tyroliennes | 14.53 s | 12.69 s |
| 12 | L'Envol | 23.18 s | 19.74 s |
| 13 | La Couronne | 21.12 s | 17.66 s |

  With the sprints between them, the route's normal time is 4:17.1 and its expert time 3:42.0:
  the ember asks 3:42, gold 4:40, silver 5:13 and bronze 7:27.5, under half of the round's 20
  minutes. A ghost keeps 10 minutes now (`MAX_GHOST_TICKS`, 12 000 ticks, about 84 KB, under the
  hub's 128 KiB), so a slow run of the route is kept whole.
- **The classic courses.** The Îles' new runs (`iles-0` 722 / 626 inputs, `iles-1` 810 / 762,
  `iles-2` 777 / 618, were 618 / 575, 787 / 492 and 821 / 743) move the medals: `skyway-53` asks
  40.5, 51.5, 58.5 and 83 s (was 43, 54, 59.5 and 84.5 s), the embers of the 81 courses are 38
  to 44 s, the slowest bronze 89 s.

### Tests and pictures

- The native tests of `common` check every module's feats against the physics and its map
  against its file; `server/tests/skyway_runs.rs` replays the 13 stages' runs and their needs;
  `server/tests/skyway_pack.rs`'s
  `the_advanced_route_chosen_in_the_waiting_room_lends_each_stage_its_own_gear` plays a round
  on it in a real server (each stage's loadout, the finish, the ghost to the hub).
- `client/src/e2e/minigame_shots.rs`'s `snapshot_the_skyway_advanced` (ignored, `UI_SNAPSHOTS=1`)
  takes the waiting room with the route chosen and each stage from above.

### Open points

- **Gear the runs do not prove.** A stage's `needs` are checked by replaying its normal run
  without each piece: that run fails, but another way may exist. La Plongée's needles can be
  floated over and the ledge after them dropped onto, so the anvil heels are lent but not needed;
  its expert line floats over one void (9 wide, 6 down: a long jump out of a slide falls 2.5
  short), then is the body's, rolls and long jumps.
- **No feat for the accessories.** The physics tests have feats for the body, the grapple, the
  ziplines, the wings and the bounces, none for the air jump, the dash, the rockets, the gusts,
  the cape, the slam or the tether's reach: those gaps are checked by the replayed runs only.
  The trace of `skyway_runs.rs` does not show a dash under way, the air jumps or the gusts spent.
- **Glass screens.** Les Rafales, La Ruée, Le Soufflet and La Plongée stand a wall of glass on
  row 8 between their lines, so that the expert line's floors are no stepping stones across the
  normal line's gaps. From afar they read as large glass walls.
- **No expert line** on Les Crochets and La Lumière.
- **The times are the tool's.** The runs are tool-assisted and brisk (about 20 s a stage on
  the normal lines): a first run of the route takes far longer than its bronze (7:27.5), and a
  round of 40 minutes ranks those still on it by how far they went.
- **The jump buffer.** Holding Jump through a landing jumps again; the runs avoid it, the game
  is unchanged.
- **Cost.** The advanced route's thirteen maps are 1.1 million cells, laid once at setup and
  put back only after a round on that route (`Game::reset`): putting both routes back after
  every round spent over half of a tick's quota of saved maps, and a `/skyway <n>` in the same
  tick then failed to lay its course.
- **The École** does not train the moves of the advanced route's accessories.

## Rests (2026-12-10)

Players asked for more time and more checkpoints. A checkpoint more in a section would shift the
gear, the gates, the score and the title of every section after it, so each section has **rests**
instead: places on its normal line, between its two checkpoints, where a fall past them takes back
to. One on each classic module, one to three on each stage of the advanced route, after its
hardest moves. They recolour blocks of the floor and add none, so that the runs, the medals, the
records and the ghosts stay. The race of the kit knows them by `Track::rest_at`, which The Maze
and The Chambers leave out.

`skyway_runs.rs` checks that the normal run goes over each rest, and that a runner standing on it
reaches the checkpoint: by a sprint, then the inputs of the normal run from there, or by the inputs
`from_rest` of the module's runs where the normal run flies over the rest too fast (L'Envol).
