module: rustcraft:disasters
# Natural disasters

Three disasters can strike the world: a tornado, a volcanic eruption and a tsunami. They really break the land, and what they leave stays: a scar of torn trees, a new mountain, a beach of sand far inland. For now only an operator calls them, with */disaster*.

## Calling one

- */disaster tornado*, */disaster eruption*, */disaster tsunami*: calls one ahead of you. A tornado forms about 140 blocks away, a volcano about 120.
- *[power]*: from 1 to 5, 3 by default. A tornado's power is its rating, EF1 to EF5.
- *[distance]*: how far ahead, in blocks.
- *[seconds]*: starts it that many seconds in, to see a later moment at once.
- */disaster list*: what rages, how far through and how far away.
- */disaster stop*: settles every disaster at once. The lava cools, the sea is back at its level, and what was broken stays broken.

At most three rage at once. A bar at the top of the screen names the nearest one. A world without the module of the disasters refuses the command.

## Each one in five acts

Every disaster goes through an omen, a rise, a peak, a wane and a scar, its aftermath. The sky darkens over it, the ground shakes near it, and you hear it coming from far away.

## The tornado

- The omen: the clouds lower and turn above the place where it will form.
- It touches down and heads back toward where you called it, passing beside you.
- The wind tears what it reaches, the weakest first: leaves, plants and glass, then wood and soil. At EF4 and EF5 it strips stone too. It scours the grass off the ground in its path.
- What it tears flies around the funnel and falls back further on, as piles of blocks.
- It pulls players and mobs toward its core and throws them up. Stay out of its path.

## The eruption

- The omen: the ground rumbles and fissures of magma glow where the volcano will rise.
- A blast opens the vent and throws blocks, then the mountain swells, of basalt and [[Cinder]], with a crater at its top.
- At its peak a column of ash rises, lightning strikes inside it, bombs of magma rain around, and rivers of lava run down the slopes. Lava that reaches water turns to obsidian.
- Pyroclastic flows rush down the cone: they burn the leaves, char the logs into [[CharredLog|charred logs]], set fire to what burns, and burn whoever they reach.
- [[VolcanicAsh|Volcanic ash]] falls over the land around and lies on it.
- In its scar the lava crusts into basalt. The new mountain stays.

## The tsunami

- It needs the open sea: at least 6 blocks deep over 32 blocks, within 300 blocks. It looks ahead of you first, then all around. Without open sea, it is refused.
- The omen: the sea draws back. The seabed lies bare, wrecks and boats on the sand.
- Then the wave comes ashore. It runs up the valleys, goes around hills, and breaks what it reaches: the faster and deeper the water, the more it breaks. Wood floats away with it.
- In the wave you swim and can drown, and the current carries you.
- The backwash pulls the water back to the sea. In its scar, sand covers the ground it flooded, and water stays in the hollows deep enough to hold it.

## What they spare

- Bedrock and the blocks that no explosion breaks.
- Everything, when the rule *blast_breaking* is off: the disasters then break nothing, though the volcano still grows.
- Chests and other containers they break drop what they held.
