# Features and modular tiers

This page maps every gameplay feature of Rustcraft to the code that owns it, the content data it
reads and the toggles that turn it off, and defines the three tiers that features are sorted
into. [ARCHITECTURE.md](../ARCHITECTURE.md) explains the crates; this page explains where a
feature lives inside them.

## The three tiers

**Tier 1, the core engine.** What every world needs whatever is played in it: chunks and the
chunk map, the block and item registries (`shared/src/content/`), the network messages, codec and
channels, the player simulation (movement, collision, inventory), terrain and biomes, saving,
joining and the session, rendering, meshing, audio playback and the UI framework. Tier 1 knows no
feature by name: it offers hooks, registries and generic data that features plug into.

**Tier 2, built-in feature modules.** Features compiled into the game (Rust in `shared`,
`server` and `client`) because they need the simulation, the renderer or the network at a level
the mod API does not reach: spells, wings, ziplines, portals, gravity crystals, combat. Each one
should own its files (`shared/src/players/<feature>.rs`, `server/src/<feature>/`,
`client/src/<feature>/`), its messages and its content file, and be turned off by a
`WorldRules` field (`shared/src/world/rules.rs`, `/gamerule`) where it can be.

**Tier 3, data packs and WASM mods.** Content and behaviour loaded at run time with no rebuild of
the game: the `.ron` files of `assets/content/rustcraft/`, the content packs beside it (the Abyss,
`assets/content/abyss/`) and the network packs of the official server (`games/*/`). Their
mods are Rust built for `wasm32-wasip2` against `crates/modapi` (and `crates/minigame-kit` for
the mini-games); see [MODS.md](./MODS.md), [MINIGAMES.md](./MINIGAMES.md) and
[content-format.md](./reference/content-format.md).

## Guardrails for a new feature

1. **Lowest tier first.** Make it data (a `.ron` entry, Tier 3) if it can be; a mod (Tier 3) if
   the mod API can express it; only then Rust (Tier 2). A missing hook of the mod API is added to
   `crates/modapi` and `server/src/mods/` rather than the feature being written in Rust.
2. **No feature names in Tier-1 files.** A Tier-1 file does not branch on a feature
   (`if abyss`, `BlockId::ZiplineCable`, a `Spell` variant): it exposes a registry, a trait or a
   generic field, and the feature registers itself. `shared/tests/tier1_boundary.rs` counts the
   known leaks in watched Tier-1 files and fails when one grows; lower its ceilings as features
   are extracted.
3. **One home per feature and side.** A Tier-2 feature keeps its logic in its own files on each
   side rather than spread through `handlers.rs`, `movement.rs` or `render.rs`; the core calls
   into it from one place.
4. **A toggle.** A Tier-2 feature a server may not want (a mini-game, a kit) is turned off by a
   `WorldRules` field, a server option or the absence of its pack, never by a code change.
5. **Data out of the code.** Numbers, recipes, items and blocks of a feature go in its content
   file (`assets/content/rustcraft/<feature>.ron`), so tuning it rebuilds nothing.
6. **Protocol discipline.** A new message adds a file to `crates/protocol/changes/` (the build
   counts them into `PROTOCOL_ID`; no number is written by hand), and lives in the messages of
   its feature, not in a generic catch-all.

## Feature inventory

Paths are relative to the repository root. "Rules" are the fields of `WorldRules`
(`shared/src/world/rules.rs`), set by `/gamerule` or by a mod for its map. Status: **core**
(Tier 1, stays), **module** (Tier 2, already mostly in its own files), **tangled** (Tier 2 with
parts inside Tier-1 files), **pack** (Tier 3, loaded at run time).

| Feature ID | Tier | Owning code (shared / server / client) | Content data | Current toggles | Modularization status |
|---|---|---|---|---|---|
| `core.world` (chunks, chunk map, terrain, biomes, blocks, items) | 1 | shared: `shared/src/world/chunk.rs`, `shared/src/world/chunk_map.rs`, `shared/src/world/terrain.rs`, `shared/src/world/biome.rs`, `shared/src/world/blocks.rs`, `shared/src/world/items.rs`, `shared/src/content/` / server: `server/src/world/generation.rs`, `server/src/world/save.rs`, `server/src/world/load_from_file.rs`, `server/src/world/unload.rs`, `server/src/world/broadcast_world.rs` / client: `client/src/world/rendering/`, `client/src/world/data.rs` | `blocks.ron`, `materials.ron`, `nature.ron`, `ores.ron`, `palette.ron`, `palette_dyes.ron`, `recipes.ron`, `tools.ron`, `structures.ron` | — | core; `chunk_map.rs` still holds the ziplines (see the audit test) |
| `core.net` (messages, codec, channels, join, session) | 1 | shared: `shared/src/messages/`, `shared/src/codec.rs`, `shared/src/channels.rs` / server: `server/src/network/` / client: `client/src/network/` | — | — | core; `shared/src/messages/mod.rs` and `server/src/network/handlers.rs` carry many feature variants |
| `core.player` (movement, collision, inventory, simulation) | 1 | shared: `shared/src/players/movement.rs`, `shared/src/players/collision.rs`, `shared/src/players/inventory.rs`, `shared/src/players/simulation.rs`, `shared/src/players/blocks.rs` / client: `client/src/player/controller.rs`, `client/src/input/` | — | `sliding`, `mantling`, `wall_kicking`, `bouncing` | core; `movement.rs` calls wings, ice axes, zipline and air moves directly |
| `core.client` (rendering, audio, UI, camera) | 1 | client: `client/src/world/rendering/render.rs`, `client/src/world/rendering/meshing.rs`, `crates/rc_audio/src/playback.rs`, `client/src/ui/`, `client/src/camera/` | `assets/lang/` | client settings | core; `render.rs` and `playback.rs` name the Abyss (audit test) |
| `core.mobs` (mobs, wildlife, spawning, pathfinding) | 1 | shared: `shared/src/world/mobs.rs`, `shared/src/content/mobs.rs`, `shared/src/messages/mob.rs` / server: `server/src/mob/mod.rs`, `server/src/mob/behavior.rs`, `server/src/mob/spawning.rs`, `server/src/mob/path.rs`, `server/src/mob/wildlife.rs` / client: `client/src/mob/` | `mobs.ron` | `mob_spawning` | core registry; kinds still listed in Rust |
| `core.sky` (day, weather, clouds, wind) | 1 | shared: `shared/src/world/weather.rs`, `shared/src/world/wind.rs` / server: `server/src/world/weather.rs` / client: `client/src/world/weather.rs`, `client/src/world/clouds/`, `client/src/world/celestial.rs`, `client/src/world/precipitation/`, `client/src/audio/weather.rs` | — | `daylight_cycle`, `weather` | core; the Veil's clouds live in `client/src/world/clouds/` |
| `survival` (health, hunger, fire, sleep, death, experience, armour, effects) | 2 | shared: `shared/src/players/game_mode.rs`, `shared/src/players/hunger.rs`, `shared/src/players/thermal.rs`, `shared/src/players/fire.rs`, `shared/src/players/sleeping.rs`, `shared/src/players/experience.rs`, `shared/src/players/armour.rs`, `shared/src/players/effects.rs` / client: `client/src/ui/hud/health.rs`, `client/src/ui/hud/food.rs`, `client/src/ui/hud/experience.rs`, `client/src/ui/menus/death.rs` | `tools.ron`, `materials.ron` | game mode, `hunger`, `natural_regen`, `fall_damage`, `item_drops` | module |
| `magic` (spells, glyphs, ether, runes) | 2 | shared: `shared/src/players/spells/`, `shared/src/players/ether.rs`, `shared/src/world/ether.rs` / server: `server/src/spells/`, `server/src/world/ether.rs` / client: `client/src/spells/`, `client/src/player/ether.rs` | `spells.ron`, `runes.ron` | `blinking` (ether runes); spells have none | module |
| `air` (wings, air moves, air accessories) | 2 | shared: `shared/src/players/wings.rs`, `shared/src/players/air.rs`, `shared/src/players/air_moves.rs`, `shared/src/players/accessories.rs` / client: `client/src/player/air_moves.rs`, `client/src/player/accessories.rs`, `client/src/ui/hud/wings.rs`, `client/src/ui/hud/rocket_fuel.rs`, `client/src/ui/hud/active_accessory.rs`, `client/src/ui/hud/accessory_feedback.rs`, `client/src/audio/glide.rs` | `tools.ron`, `crafting.ron`, `emberforged.ron` | `gliding`, `flapping`, `air_jumping`, `rocketing`, `slow_falling`, `charged_jumping`, `slamming`, `gusting`, `dashing`, `jetpacking`, `magnetising` | tangled: called from `shared/src/players/movement.rs` |
| `traversal` (grapple, ziplines, ice axes, rift pearls) | 2 | shared: `shared/src/players/grapple.rs`, `shared/src/players/zipline.rs`, `shared/src/players/ice_axes.rs`, `shared/src/world/zipline.rs`, `shared/src/world/pearl.rs` / server: `server/src/world/ziplines.rs`, `server/src/mob/pearl.rs` / client: `client/src/player/grapple.rs`, `client/src/player/zipline.rs`, `client/src/audio/zipline.rs`, `client/src/ui/hud/grapple_hint.rs` | `ziplines.ron`, `tools.ron` | `grappling`, `ziplining`, `climbing`, `rift_pearls`, `rift_pearl_damage`, `rift_pearl_cooldown` | tangled: ziplines in `shared/src/world/chunk_map.rs` |
| `combat` (crossed blades, fencing, bow, shield) | 2 | shared: `shared/src/players/melee.rs`, `shared/src/players/fencing.rs`, `shared/src/players/bow.rs`, `shared/src/players/shield.rs`, `shared/src/players/hands.rs` / server: `server/src/mob/combat.rs`, `server/src/mob/arrow.rs` / client: `client/src/player/blows.rs`, `client/src/player/off_hand.rs`, `client/src/player/duel.rs`, `client/src/audio/blows.rs`, `client/src/ui/hud/hit_marker.rs`, `client/src/ui/hud/duel_bars.rs` | `tools.ron`, `crafting.ron` | `pvp`, `combat` (`classic` / `crossed`) | module |
| `engineering` (signal, logistics, rails, TNT) | 2 | shared: `shared/src/world/signal.rs`, `shared/src/world/logistics.rs`, `shared/src/world/rails.rs`, `shared/src/world/explosion.rs` / server: `server/src/world/signal.rs`, `server/src/world/logistics.rs`, `server/src/world/explosion.rs`, `server/src/mob/minecart.rs` / client: `client/src/world/tnt.rs` | `signal.ron`, `logistics.ron`, `rails.ron`, `tnt.ron` | `blast_breaking` | module |
| `disasters` (tornado, eruption, tsunami) | 2 | shared: `shared/src/world/disasters/` / server: `server/src/world/disasters/`, `server/src/world/flow.rs` (holds the water of a tsunami) / client: `client/src/world/disasters/`, `client/src/world/precipitation/` (ash), `client/src/audio/blocks.rs` (break-sound throttle) | `disasters.ron` | module `rustcraft:disasters`; `blast_breaking` | module; started by `/disaster` only; `ChunkMap.disasters` and `push_player` in the movement step are hooks in Tier-1 files |
| `electricity` (power networks, in the world and aboard vehicles) | 2 | shared: `shared/src/world/power/` (`aboard.rs`: the networks of a vehicle's grid; `regen.rs`: the air regenerator) / server: `server/src/world/power/` (`aboard.rs`, `plug.rs`: the ship plug and shore socket), `server/src/world/rooms.rs` (the regenerator's air), `server/src/vehicles/forces.rs` (electric motors, ion thrusters) / client: `client/src/world/power/`, `client/src/audio/vehicles.rs`, `client/src/ui/hud/mount.rs` (the charge aboard) | `electricity.ron` | module `rustcraft:electricity` (needs `rustcraft:engineering`); `drilling` | module; `ChunkMap` holds the power cells and the lines, hooks in a Tier-1 file; aboard, fields of `Vehicle` and its physics |
| `portals` | 2 | shared: `shared/src/world/portal.rs` / server: `server/src/world/portals.rs` / client: `client/src/portal/` | `tools.ron`, `crafting.ron` | — | tangled: portals held by `shared/src/world/chunk_map.rs` |
| `gravity` (gravity crystals, zones) | 2 | shared: `crates/rc_core/src/gravity.rs`, `shared/src/world/crystals.rs`, `shared/src/players/turned.rs`, `shared/src/world/zones.rs` / client: `client/src/world/crystals.rs`, `client/src/camera/gravity_turn.rs`, `client/src/audio/gravity.rs` | `blocks.ron`, `crafting.ron` | — | module |
| `vehicles` (player-built boats, cars, planes and airships) | 2 | shared: `shared/src/vehicles/`, `shared/src/messages/vehicle.rs` / server: `server/src/vehicles/` (Rapier) / client: `client/src/vehicles/`, `client/src/audio/vehicles.rs`, `client/src/ui/hud/mount.rs` | `vehicles.ron`, `assets/vehicles/` (prefabs) | — | module; players aboard handled in `shared/src/players/movement.rs` and `simulation.rs` |
| `world_edit` (Architect mode: boxes drawn, filled, carved, copied, pasted, stacked; undo; blueprints kept in the game folder) | 2 | shared: `shared/src/world/world_edit.rs` / server: `server/src/world_edit/` / client: `client/src/world_edit/` | — | operators only; Creative only on the client | the server's `WorldEditModule`; `/fill`, `/undo`, `/redo` in `server/src/network/commands.rs`; buttons and wheel taken in `client/src/player/interactions.rs` and `client/src/ui/hud/hotbar.rs` |
| `stations` (crafting, furnace, enchanting, anvil, alchemy) | 2 | shared: `shared/src/world/crafting.rs`, `shared/src/world/furnace.rs`, `shared/src/world/enchantments.rs`, `shared/src/world/anvil.rs`, `shared/src/world/alchemy.rs`, `shared/src/players/enchanting.rs`, `shared/src/players/anvil.rs` / server: `server/src/world/furnaces.rs` / client: `client/src/ui/hud/inventory/furnace.rs`, `client/src/ui/hud/inventory/anvil.rs`, `client/src/ui/hud/inventory/engraving.rs` | `stations.ron`, `crafting.ron`, `enchanting.ron`, `recipes.ron`, `emberforged.ron` | — | module |
| `villages` (villagers, trade, orders, cartography) | 2 | shared: `shared/src/world/trade.rs`, `shared/src/world/orders.rs`, `shared/src/world/cartography.rs` / server: `server/src/mob/villager.rs`, `server/src/mob/village.rs`, `server/src/world/orders.rs`, `server/src/world/cartography.rs`, `server/src/world/generation/village/` / client: `client/src/ui/hud/inventory/trade.rs`, `client/src/ui/hud/minimap/cartography.rs` | `villages.ron`, `mobs.ron` | — | module |
| `boss` (Ember Mother, guardians, dungeons, depths) | 2 | shared: `shared/src/world/lair.rs`, `shared/src/world/depths.rs` / server: `server/src/mob/boss.rs`, `server/src/mob/cinder.rs`, `server/src/mob/guardians.rs`, `server/src/mob/guards.rs`, `server/src/world/generation/dungeon/` / client: `client/src/ui/hud/boss.rs`, `client/src/ui/hud/depths.rs` | `guardians.ron`, `emberforged.ron`, `mobs.ron` | — | module |
| `bots_ghosts` (bots and race ghosts for mods) | 2 | server: `server/src/bots.rs`, `server/src/bots/hand.rs`, `server/src/ghosts.rs` / client: `client/src/player/ghost.rs` / kit: `crates/minigame-kit/src/bot_ai.rs`, `crates/minigame-kit/src/ghost.rs` | — | used only by mods that ask for them | module (driven by the mod API) |
| `habitants` (AI players of the official network) | 3 | `crates/habitants/` (separate workspace); server: `server/src/bots.rs` (`spawn_habitant`), `server/src/mods/host.rs`, `server/src/init.rs` (`ServerOptions::habitants`); used by `games/lobby/mod/` and `hub/` | — | `ServerOptions::habitants` | pack-side library; see [habitants.md](./reference/architecture/habitants.md) |
| `abyss` (the Abyss shaft, the Veil, its creatures) | 3 | pack: `assets/content/abyss/mod/` (`common`, `worldgen`, `gameplay`); server host: `server/src/mods/`; shared: `shared/src/world/sky_wells.rs`, `shared/src/world/zones.rs` / client: `client/src/scenery/veil.rs`, `client/src/world/under_veil.rs`, `client/src/world/clouds/veil.rs`, `client/src/world/zone_look.rs` | `assets/content/abyss/abyss.ron` | always loaded when the pack folder is present (`shared/src/content/files.rs`, `load_packs`) | tangled: the pack is Tier 3 but the client and `shared` still name it (audit test) |
| `minigames` (network packs, Le Brasier, the kit) | 3 | packs: `games/{arena,bedwars,bombercraft,chambers,course,descent,floor,lobby,orb,overload,pass,pit,redline,replica,skyblock,skyway,vertigo,wall,weightless}/mod/`; kit: `crates/minigame-kit/`; API: `crates/modapi/`; server: `server/src/mods/network.rs`, `server/src/mods/maps.rs`, `server/src/world/saved_map.rs` / client: `client/src/ui/hud/round_hud.rs`, `client/src/ui/hud/waiting_room.rs`, `client/src/ui/menus/round_results.rs`, `client/src/ui/menus/shop.rs`, `client/src/ui/menus/workshop.rs`, `client/src/ui/menus/game_night.rs`; hub: `hub/` | `minigames.ron`, `games/*/maps/` | `--network-pack` (`ServerOptions`), rules set per map by the mods | pack; a few names (`bedwars`) remain in `shared/src/commands.rs` and the client |
| `mods.host` (the WASM runtime and the mod API) | 1 | server: `server/src/mods/` / API: `crates/modapi/` (separate workspace) | packs' `*.wasm` (built by `just build-mods`) | none (packs present are loaded) | core; the extension point for Tier 3 |

## Workspace notes

- The root workspace excludes every folder that is a Cargo workspace of its own (`Cargo.toml`,
  `[workspace] exclude`): `hub`, `crates/modapi`, `crates/minigame-kit`, `crates/habitants`,
  `assets/content`, `games` and `server/tests/fixtures`.
- The `trapline` mini-game was removed (hub migration `0032_network_remove_trapline.sql`); only
  tests mention its name now (`hub/tests/network_config.rs`, `games/lobby/mod/common`).
