# Gravity crystals — design

2026-12-04. The owner approved the study "Cristaux de gravité" (artifact
https://claude.ai/artifact/NRPVQh5BupYQcJbVvyjqKJ) and asked for its implementation on
`feat/gravity-crystals`. Choices taken: the study's recommendations.

## What the player sees

A gravity crystal is a small block placed against any of the six faces of a solid block. It makes
that face a floor: within its field a player is pulled toward the block that holds the crystal,
walks on walls, under bridges, on ceilings, and falls into the void when it leaves the field.
Outside every field the world's gravity takes over. A crystal goes out while it receives a signal.

## The rules

- **Six directions only.** `shared::gravity::Gravity` (`Down`, `Up`, `North`, `South`, `East`,
  `West`), named by where it pulls. Turning between the world and a body's frame is a signed
  permutation of the axes (`to_world`, `to_local`, `cell_to_world`): exact on the client and the
  server, and an axis-aligned box stays axis-aligned. Never sin/cos in the simulation.
- **The field.** A crystal in cell `c` pulls along `pull` (from `c` to the cell holding it). Its
  field is the cells `q` with `|q - c|` ≤ 4 on both axes across the pull (9×9 cells) and
  `k = (c - q)·pull` in `0..=3` (4 cells deep, its own layer included). A point is in it by the
  cell it is in. Strength: the world's (`GRAVITY`, 30 blocks/s²).
- **Which gravity.** By the player's centre: if it is in a lit crystal's field that pulls the way
  the player's current gravity pulls, keep it (sticky); else the nearest lit crystal (distance
  from the centre to the crystal cell's centre, ties broken by a fixed order so both sides agree)
  whose field holds the centre; else `Down`.
- **Room for the body.** On a change, the 0.6×1.8×0.6 box lies along the new axis. A quarter turn
  keeps the feet where they are (new centre = old centre − old_up·0.9 + new_up·0.9); a half turn
  keeps the centre. If that box collides, try nudges of up to 0.6 block (six steps, along the new
  up and both ways along the two other axes, in a fixed order); if none fits, refuse the change
  (the body keeps its gravity and nothing moves).
- **No flip-flop.** A change is accepted only if, at its re-anchored place, the selection with the
  new gravity as current would choose the new gravity again. Without it the gravity flickers at
  every step at a field's edge (the prototype counted 19 flips in 4 s).
- **The flip.** Physics changes at once; the velocity is kept as is in the world (so a jump across
  a border goes on in the new frame); `on_ground` false; the fall distance restarts. Only the view
  eases, over 300 ms (setting 0–600 ms).
- **The look.** Keep where the player looks as much as possible, as `Look::through` does for
  portals, then the mouse turns about the new up. When the kept look would be steeper than ~45°
  in the new frame, take the smaller of the two candidate rotations (see the prototype's
  `reupright`): otherwise walking into a wall while looking a little down turns the view 180°.
- **Kept as before.** Liquids flow to the world's down; in a liquid the field does not apply (a
  body in a liquid is in `Down`). Creative flight keeps the frame it had, without gravity (no
  selection while flying; up/down keys along the frame's up). Elytra fold on entering a field (no
  gliding unless `Down`). Bed, chair and mount only under `Down`. Fall damage counts along the
  gravity, as today. Falling out of the world stays by world height.
- **Portals.** Under `Down` nothing changes. Under another gravity, portal crossing may be left
  out in the first version (the portal cells are then plain walls for a turned body); the gravity
  is selected again after any crossing.

## The engine

- `Player` gets `gravity: Gravity` (default `Down`), carried by the movement state the client
  replays (`MovementState` / reconciliation) and by `PlayerUpdateEvent` for other players.
- `simulate_player_movement` turns the player into its frame at the start (position, velocity,
  camera) and back at the end; the existing algorithms (`move_vertically`,
  `apply_wished_direction`, `climb`, step-up, sneak edge, conveyor, cushions, ladders) run
  unchanged on a "turned" view of the world whose queries (collision box, block at a cell,
  conveyor push, liquid) map cells and boxes to the world. Under `Down` the result is
  bit-identical to today: every existing test of `movement.rs` passes untouched.
- `check_player_collision` keeps its algorithm; only the box's half size is permuted
  (`Gravity::half_size`). `is_terrain_loaded` checks the chunk on the pull side.
- Crystals are indexed per chunk in `ChunkMap` (like the portals), updated when blocks change and
  when chunks load or unload, so the selection looks at a few crystals, not at blocks.
- The block: `GravityCrystal`, placed on six faces like the ejector (`faces_six_ways`), no
  collision (walk through it like a torch), light 10 teal while lit; a signal puts it out (a
  state bit, like a lamp). Rendered as a gem floating above a slate socket, teal motes falling
  toward the face (client), a hum near it and a "whoomp" on a flip.
- Dropped items and arrows fall along the gravity of the field their centre is in (no sticky rule
  needed for them, no flip room check: they are small). Mobs: they fall along the field
  (simple), they do not walk on walls (later).
- Obtaining: rare in the Abyss pack's loot, plus a recipe once found. A Codex entry.
- Protocol: `PROTOCOL_ID` is bumped once, at merge time, to main's + 1.

## Lots

0. Gravity frame (movement in the turned frame, `Player::gravity`, tests in six directions).
1. Crystal block, index and fields (block, placement, signal, light, index, selection,
   re-anchoring, wiring into `simulate_player_movement`).
2. Camera and flip (look relative to the frame, 300 ms ease, third person, hand).
3. Network and other players (state replayed through a border, bodies oriented).
4. Look and sound (gem, socket, motes, glow, hum, whoomp; e2e screenshot upside down).
5. World (items, arrows, mobs falling, signal, loot and recipe, Codex, changelog).

Reference prototype (rules exactly as above, JavaScript): `.superpowers/sdd/gravity/reference/`
(`sandbox.js` Core: `inField`, `selectGravity`, `reanchor`, `reupright`, `stepPlayer`), not in git.
