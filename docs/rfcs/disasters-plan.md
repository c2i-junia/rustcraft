# Natural disasters — implementation plan

> For agentic workers: implement task by task; each task ends with its targeted tests green and a
> commit. Owner rules: no full `just check`/`just test-fast` on this machine (targeted tests,
> `cargo clippy -p`, `cargo fmt`, `just prepush`), `play` profile built at the end of each lot.

**Goal:** the three disasters of `docs/rfcs/disasters.md`, playable with `/disaster`.

**Architecture:** pure shared model (`shared/src/world/disasters/`: spec, phases, tornado wind,
cone, shallow water, debris flight, messages) read by both sides; a server director
(`server/src/world/disasters/`) that steps each disaster at world ticks before the liquids and
edits the world through a budgeted edit stream; a client (`client/src/world/disasters/`) that
mirrors the active disasters from `rustcraft:disasters` feature messages and draws them
(volumes pass, flying blocks, local sky, rumble, boss bar, sounds).

**Spec:** `docs/rfcs/disasters.md` (calls D1–D12). Recon notes: file:line map of the hooks used.

## Global constraints

- Time: a disaster's time is the server's real-time tick (60 Hz, `RealtimeTick`); the client
  reads it from `RemoteClock::render_tick`; a player's push reads `PlayerFrameInput::remote_tick`
  on both sides (D12: close, not exact).
- Every block change of a disaster goes through the edit stream (≤ 600 edits per world tick,
  nearest to players first); none outside the footprint (damage radius + 48).
- Explosion rules apply: `blast_breaking` off → nothing breaks; bedrock and blocks without blast
  resistance never break; containers drop their contents; portals refitted.
- Module `rustcraft:disasters` (`ids::DISASTERS`), on by default in the full game.
- No literal player text in code: lang keys in `assets/lang/{en,fr}.ron`.
- Tests: behaviour, relations, no tuned values, no goldens.

## Review focus

1. A disaster started where chunks are not loaded (far edge of the footprint): edits skip, never
   panic; flights that leave the loaded world end `Lost`.
2. A client that joins mid-disaster: gets `Begin` (+ bed/keyframe for a tsunami); an `End` for
   an unknown id is ignored.
3. `/disaster stop` during each phase: the world is left settled (no lava source left by it, sea
   at sea level in the tsunami's domain).
4. Server restart with an active disaster: the record settles at load and is removed.
5. `blast_breaking` off: no disaster edit breaks anything (cone growth and lava still allowed? —
   no: growth is building, allowed; breaking is not).

## Lot 1 — Foundation

1. Shared model (done): `DisasterSpec`, phases, `ActiveDisasters` on `ChunkMap`, `push_player`
   in the movement step, tornado wind/path, cone, shallow water, debris `Flight`, `DisasterMsg`.
2. Module + command: `ids::DISASTERS` in `OFFICIAL_MODULES`, `[[modules]]` in `pack.toml`;
   `COMMANDS` entry `disaster` (`Arg::Word(kinds + stop/list)`, power, distance);
   `Command::Disaster(DisasterCommand)` parsed; run by the handler (needs the director); replies
   with `ModLangChat` keys `disaster.*`; `just docs`.
3. Director: `Disasters` resource (list, next id, per-disaster state enum by kind), systems in
   `SimulateStage::BlockChanges` before `liquid_flow_system`: `step_disasters_system` (time,
   phases, damage → edit queue, debris), `apply_disaster_edits_system` (budget), messages to
   players in range (`Begin` on entering range, `Debris`, `End`), entity pushes (mobs, items).
   Saved record `disasters.ron`, settle at load.
4. Client mirror: `ClientDisasters` resource from messages, `ChunkMap.disasters` kept in sync;
   time from `RemoteClock`. Break-sound throttle in `audio/blocks.rs` (nearest few per frame).
5. Client visuals common: flying blocks (one mesh rebuilt per frame from `block_item_mesh`
   pieces, or instanced), volumes pass (fullscreen raymarch, primitives buffer), local sky
   (overcast floor + tint), local rain, camera rumble, boss bar, sound loops.

## Lot 2 — Tornado

Damage disk sampling, tearing by `tearing_speed(blast_resistance)`, grass scour, depth cap per
column for natural ground, debris launch, landing piles; funnel + debris skirt + wall cloud
volumes; local storm lightning; tests: leaves before stone, footprint respected, budget.

## Lot 3 — Eruption

Content: `volcanic_ash`, `cinder`, `charred_log` (data + textures). Cone growth shell, vent
blast, lava rivers (steepest descent, crust to basalt, obsidian at water), bombs (ballistic
magma), surges (burn), ash blanket, volcanic lightning; emissive lava/magma/fire in HDR; column
and surge volumes; tests: ground rises, lava cools to basalt at the end.

## Lot 4 — Tsunami

Placement (open sea along the facing), bed sampling, server sim + drawdown edits, keyframes,
client sim + blend, wave mesh with water look and foam, damage by depth × speed², floating
debris, sand deposit, end rewrite of voxel water; tests: seabed exposed, flood beyond beach, sea
at sea level at the end.

## Lot 5 — Finish

Sounds (`tools/assetgen` target `disaster_sounds`), Low/Off fallbacks, perf scopes and budgets,
in-game pictures (`e2e::places`), `changelog.d/` fragment, `docs/FEATURES.md`, Codex guide,
protocol change file, artifact updated.
