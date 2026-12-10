---
kind: feature
area: mobs
protocol: true
---
Giants, first part: the Cairn Titan, the Ember Wyrm and the Stone Behemoth, creatures from 8 to 128 blocks tall. Operators bring one with `/giant <titan|wyrm|behemoth> [size]`, about one and a half of its sizes in front of them, the wyrm in the air; each has four spawn eggs in Creative (its native size, Great, Huge and Colossal).

A giant is drawn and boxed at its size and has health to match. It is seen and heard from as far as your render distance plus its size (up to 768 blocks), wakes whenever a player can see it, and its voice carries eight times its size. The titan and the behemoth roam the land around where they came, climbing slopes step by step, turning from cliffs and never walking into terrain not loaded; the wyrm circles high above.

Their footfalls shake the camera, raise dust, boom from afar a little late with the distance, and crush what they tread on by their size, with no drops: leaves, plants, glass and wood under any giant, soil from 24 blocks, stone and anything no harder than iron from 48, never obsidian, containers, furnaces, portals or bedrock. Grass trodden turns to dirt, and from 40 blocks a footprint sinks into the ground. The new world rule `giant_breaking` (on by default; in the Rules panel, Advanced, under World: Giants break blocks) turns the crushing off. They do not fight yet.
