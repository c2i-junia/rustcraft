# Writing a mod

New to mods? [Write your first mod](./tutorials/first-mod.md) makes one step by step; this page
is the reference.

The properties of the content are data (`docs/reference/content-format.md`). Its behaviour, for new content, is a
mod: a Rust crate compiled to a WebAssembly component, which the server loads with wasmtime and
replaces while it runs, keeping its state. The engine stays Rust; a mod adds rules to it without
a build of the game. The design, with its reasons, is `docs/rfcs/wasm-mods.md`.

Every Rust example of this page is a file of the repository, named above it: the shaft pack
(`server/tests/fixtures/packs/shaft/`), which uses every part of the API once, or the probe pack
of the server's tests (`server/tests/fixtures/packs/probe/`). The shaft is the first Abyss, kept
as the worked example; the game's own pack is `assets/content/abyss/`.

## What a pack is

A pack is a folder of `assets/content/`, beside the base game's `rustcraft/`. It holds:

```
server/tests/fixtures/packs/shaft/
  shaft.ron                      its content: blocks, items, recipes, mobs (docs/reference/content-format.md)
  gameplay.wasm                  built from mod/gameplay, ignored by git
  worldgen.wasm                  built from mod/worldgen, ignored by git
  mod/Cargo.toml                 a cargo workspace of its own: gameplay, worldgen, common
  mod/Cargo.lock                 committed
  maps/                          its saved maps, if it has any (Saved maps, below)
```

- Its `.ron` files are read after those of the base game, packs in the order of their names.
  Names are global: a pack prefixes its own (`abyss_seal`, `abyss_key`). Its items may be
  accessories that grant the engine's moves (`accessory`, `docs/reference/content-format.md`).
- Its mods are two components, both optional: `gameplay.wasm` (hooks on blocks, mobs, commands,
  timers, a state) and `worldgen.wasm` (what the pack adds to the chunks the world generates). A
  crate named `gameplay` builds the first, a crate named `worldgen` the second: the file is
  named after the crate.
- Its assets are not in the pack: textures go in `assets/graphics/base_textures/`, sounds in
  `assets/sounds/`, models in `assets/models/animated/`, as for the base game. A pack's own sounds
  are best kept in a folder of its name (`sounds/abyss/seal_open.ogg`).
- The `.wasm` files are built, never committed. A release carries them, without the `mod/`
  sources; players never build.

A network pack, a map or a game of the official network, is a folder of `games/` laid
out the same, with no `.ron`: it defines no block nor item. A server runs its mods only with
`--network-pack <pack>` (with `--ephemeral --world-type void`, which the realm agent passes): a
game or a solo world never loads it. `just build-mods [pack...]` and `just mod-dev <pack>` build it
as the others; its name must differ from those of the packs of the content.
The games of the network are written with the kit of the mini-games, `crates/minigame-kit/`
(phases, countdown, teams, spectators, side panel, results and the way back to the lobby):
`docs/MINIGAMES.md`.

`mod/` is excluded from the root workspace (`exclude = [..., "assets/content", ...]` in the root
`Cargo.toml`), so `cargo build`, `clippy` and `test` of the game never see it. The repository's
`.cargo/config.toml` still applies to it: its `dev` profile uses the Cranelift backend, which
cannot emit wasm, so a mod is never built in `dev`, only in `release` or `mod-dev`, which the
workspace of the pack defines. `server/tests/fixtures/packs/shaft/mod/Cargo.toml`:

```toml
[workspace]
resolver = "2"
members = ["common", "gameplay", "worldgen"]

[workspace.dependencies]
common = { path = "common" }
rustcraft-modapi = { path = "../../../../../../crates/modapi" }
serde = { version = "1", features = ["derive"] }

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
strip = true
panic = "abort"

# Built at each save while a mod is worked on: `tools/dev/build-mods.sh --dev`.
[profile.mod-dev]
inherits = "release"
opt-level = 1
lto = false
codegen-units = 256
incremental = true
strip = false
```

and `server/tests/fixtures/packs/shaft/mod/gameplay/Cargo.toml`:

```toml
[package]
name = "gameplay"
version = "0.0.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
common.workspace = true
rustcraft-modapi.workspace = true
serde.workspace = true
```

`common` is a plain library the two components share (the site of the shaft and its strata). It
is pure, so `just check` tests it natively.

## Building and the dev loop

```
just build-mods              # every pack, profile release: <pack>/gameplay.wasm, worldgen.wasm
just build-mods abyss        # that pack only
just build-mods lobby floor  # those packs only; an unknown name fails with the list of the packs
just build-mods --dev abyss  # profile mod-dev: quick to rebuild (0.2 s for a change)
just mod-dev abyss           # builds the pack at each save under its mod/ or crates/modapi/
```

`tools/dev/build-mods.sh` builds each `mod/Cargo.toml` of `assets/content/*/` and of
`server/tests/fixtures/packs/*/` for `wasm32-wasip2` (a target `rust-toolchain.toml` installs),
in `target/mods/<pack>/`, and copies each component to `<pack>/<crate>.wasm` through a
temporary name, so that a server never reads half a file; a component whose bytes did not
change is touched instead, so that a `.wasm` is never older than its sources. `just mod-dev`
needs `inotifywait` (inotify-tools).

`just check`, `just test`, `just play`, `just debug`, `just brp`, `just release` and both
release folders build the mods first. A server whose pack has `mod/Cargo.toml` and no `.wasm`
starts without the mod and tells it (`Mod abyss is not built: run just build-mods abyss`). One
whose `.wasm` is older than a file of its `mod/` or of a crate its `Cargo.toml` reaches by a path
(`crates/modapi`, `crates/minigame-kit`...) logs a warning, and loads it all the same.

**Compiled code.** A `.wasm` is compiled to machine code when it is loaded (Cranelift, on
every core): the Abyss's worldgen takes a few hundred milliseconds. The code is kept, by the
bytes of the `.wasm`, in the memory of the process and in `~/.cache/rustcraft/wasm`
(`$XDG_CACHE_HOME`), its 48 last used: a server started again, a world opened again, or another
server of the same computer, loads it in a millisecond or two.

**Hot reload.** A running server (solo included) watches `content/` and `network/`: 200 ms after a `.wasm`
is saved, or at once on `/reload` (which reads the `.ron` files and the mods together), at a
tick boundary, each changed `gameplay.wasm` is:

1. compiled and instantiated;
2. given `init`, whose registrations are checked against the content (new names resolve first);
3. handed the state of the running instance (`save` on the old one, `load` on the new one);
4. swapped in, with its tables. The players are sent the new list of the mods' commands if it
   changed, for the completion of the chat.

A failure at any step keeps the old instance running, untouched, and tells why. A `.wasm` of
the same bytes is not reloaded. A pack whose `gameplay.wasm` is gone is unloaded. A
`worldgen.wasm` saved again, or added to a pack, even one built after the server started, is
used by the chunks generated from then on; the chunks already made keep what they hold. A
disabled mod (below) is started again, from `init` and without its state, by `/reload`, or by
a save of its own `.wasm` with other bytes; a save of another pack's leaves it disabled.

`just check-content` (the server's `--check-content` without a folder) also loads the mods of
every built pack, its `gameplay.wasm` and its `worldgen.wasm`, and runs their `init` against the
content of the files; a worldgen reads the ground of the default world of the seed 0. Its first
failure is printed as `error: mod <pack>: <reason>`. A pack that is not built is left out. No
hook but `init` runs.

## The hooks

| Hook (`Gameplay::`) | Registered in `init` with | Called |
|---|---|---|
| `init(reg) -> Self` | | once, first; registrations are open during `init` only |
| `use_block(event)` | `reg.on_use(block)`: the block must be `behaviour: Scripted` | for each right click on it, in `Simulate` right after the inputs of the tick |
| `use_item(event)` | `reg.on_use_item(item)`: any item, the game's included | for each right click with the item held, in `Simulate` right after the inputs of the tick, in place of what the item does; not while its cooldown runs (`players::set_cooldown`) |
| `use_mob(event)` | `reg.on_use_mob(kind)`: any kind of mob, the game's included | for each press of the right button on a mob of the kind, in `Simulate` with the blows of the players, in place of what the click does (a villager's trades); a button held calls it once |
| `random_ticks(events)` | `reg.on_random_tick(block)`: any block, the game's included | once per tick, with every random tick of the tick of the blocks registered, when there are any; the game's own rule for the block still runs |
| `tick(now)` | `reg.every(ticks)`, at least 1 | on the ticks `now` that `ticks` divides |
| `think(kind, mobs)` | `reg.think(kind)`: a kind of a pack | every 4 ticks (5 a second), per kind, with the mobs of the kind whose ground is loaded, when there are any |
| `command(name, args, player)` | `reg.command(name, usage)`, or `reg.command_for_all(name, usage)` | for `/name ...`, an operator's command, or every player's with `command_for_all`; the text of `Ok` or `Err` is the answer, written in each player's language when it is a text of the language files made by `client::lang_line(key, args)`. The chat of the players shows the usage while they type the command, and Tab completes its arguments from it: a bare word (`buy`) is suggested as it is, the choices of `<a\|b>` or `[a\|b]` each, a short range (`<0-4\|auto>`, 16 numbers at most) its numbers, a name (`<offer>`) nothing. So `/play <floor\|course\|...>` suggests the games; any argument is still sent to the mod. |
| `locate(place, from)` | `reg.locate_place(place)` | for `/locate place`; the answer is worded as the game's |
| `player_joined(player)`, `player_left(player)` | `reg.on_players()` | once the player is in the world; once it has left, no longer connected |
| `player_died(player, killer)`, `player_respawned(player)` | `reg.on_players()` | once per death, `killer` the player who killed it (an arrow's shooter, a blow's striker; `None` for the rest); once it is back to life, where it respawned |
| `block_broken(event)`, `block_placed(event)` | `reg.on_blocks()` | once a player broke a block, or placed one |
| `chat(player, message)` | `reg.on_chat()` | for each message of the chat, not a command, of a player or of a bot (`bots::say`, the mod's own bots included), once it was sent to everyone, with the events of the next tick; not for a message refused (a mute, too fast) |
| `queue_result(player, outcome)`, `profile_result(player, profile)`, `games_result(games)`, `report_result(credited)`, `ghost_saved(course, account, saved)`, `ghost_loaded(request, ghost)` | `reg.on_network()` | on a later tick than the call of `network` they answer (below) |
| `save() -> Vec<u8>`, `load(bytes)` | | on a reload, at each save of the world and when the server starts (below) |

A use event holds the cell, its block, the player and the item held (`held`, `None` for an
empty hand). A tick event holds the cell and its block. A block event (`BlockEvent`) holds the
cell, the block (the one broken, or the one placed: a lantern placed under a block is its
hanging lantern) and the player.

**The events of the players and of the blocks** come at the end of the simulation of the tick
(`mods::events_system`), after every source of damage, in the order they happened: the joins,
the leaves, the respawns and the blocks queued where they happen (`ServerWorldMap::mod_events`),
then the deaths of the tick, which the host finds itself, in the order of the players' ids. A
death is told once, and a player who died and respawned within a tick is told both, in order. A
player who joins dead (saved so) is not told dying again. Only what the players do is told: a
block a mod, a mob, fire or the flow changes is not. They are queued only while a mod that runs
asked for their kind. A death of a player by another player's blow is queued where the blow lands
(`ModEvent::Died { killer }`), which the host tells as it is. A click while sneaking places a block
against a `Scripted` block instead of calling the hook, as on a chest.

**The click is predicted neutral.** A mod runs on the server only. A `Scripted` block, as data
both sides share, consumes the click on the client and on the server alike: nothing is placed
against it, the held item is not used, and nothing changes. What the hook changes (blocks, the
inventory) reaches the client one round trip later, as any change of the server does. A
`Scripted` block whose pack is absent or disabled consumes the click and does nothing.

**An item of a mod** (`reg.on_use_item(item)`) is handed its right clicks in the same way: the
client is told the items the mods registered (`ModNames::used_items`), and on both sides a right
click with one held places nothing, uses nothing and opens nothing, whatever it aims at; the
button must be released before the next. `use_item` gets an `ItemUseEvent`: the player, the
item, the block aimed at within reach (`target`, `None` at the sky) and the cell against its
aimed face, where a block would go (`against`). A cooldown the mod sets
(`players::set_cooldown(p, item, ticks)`) shows on the recharge gauge under the reticle while the
player holds the item, and the clicks during it are not handed to the mod. Cooldowns are not
saved, and go with the player when it leaves.

**A mob of a mod's kind** (`reg.on_use_mob(kind)`) is handed the right clicks on it in the same
way, on the server: `use_mob` gets a `MobUseEvent` (the player, the mob's id and its kind), once
per press of the button, and the click does nothing else (no trades, no shears, no feeding). A
left click still hits it. The lobby's hosts are villagers a click on shows the card of a mode; the
shopkeepers of Bed Wars open its shop (`client::set_shop`).

Registrations that fail the load, with these reasons:

- `/<name> is a command of the game`; `/<name> is a command of another mod`;
- `/locate <place> is a place of the game`;
- `on-use names <block>, which is not behaviour: Scripted`;
- `<on-use|on-random-tick> names block <n>, which the content does not have`;
- `on-use-item names item <n>, which the content does not have`;
- `on-use-mob names mob <n>, which the content does not have`;
- `think names mob <n>, which the content does not have`; `think names <mob>, which is not a
  kind of a pack`;
- `every 0 ticks: it must be at least 1`;
- a command of `command_for_all` is checked as one of `command`.
- a registration outside `init` disables the mod: `the registry is open during init only`.

## The API, by module

`use rustcraft_modapi::prelude::*;` brings the modules, the types and `serde`'s derives. Nothing
the host offers calls back into the mod. Every number a function takes or gives is one of this
process; positions are in blocks.

| Module | Functions | Limits and rules |
|---|---|---|
| `content` | `block(name)`, `item(name)`, `mob(name)`, `item_of(block)`, `item_light(item)` | Panics with the name when the content has none. The numbers are stable while the process lives, not across runs. `item_of` is the item that places the block, `None` for a block no item places (water). `item_light` is the light, 0 to 15, the item gives held in a hand, as the client draws it: that of the block it places (a torch 14), 0 for an item that places none |
| `world` | `now()`, `is_loaded(pos)`, `get_block(pos)`, `set_block(pos, block)`, `find_nearest(from, radius, blocks)`, `find_in_box(region, blocks, limit)`, `flood_remove(start, blocks, limit)`, `drop_item(item, count, at)`, `set_time_of_day(tick)`, `set_rail(pos, shape, powered)`, `string_zipline(a, b)`, `explode(blast)`, `set_blast_shields(regions)`, `set_chest_team(pos, team)`, `prime_tnt(pos, fuse, blast)`, `primed_tnt(id)` | `explode(Blast { at, power, breaks, only, hurts, stops })` blows a blast up as a TNT does (`TNT_POWER` is 4, at most 10): it breaks the cells within about `power` blocks by their blast resistance (the content's `blast`, the hardness by default; obsidian, bedrock and the liquids never), when `breaks`, as far as the rule `blast_breaking` and the shields let it, and only the cells of `only` when given (4096 at most); it lights the TNT it reaches in any case; it hits the players and the mobs within twice the power, the harder the nearer and the more of them it sees past the blocks, throws them away, and hurts the mobs, and the players too when `hurts` (they die "blown up"). It returns the cells it broke and each player it hit with the points the hit is worth (`BlastResult { broken, hits: [BlastHit { player, damage }] }`), for a mod that hurts the players itself. Every client within 160 blocks sees and hears it. `stops` lists blocks that stop the blast as bedrock does (a game's blast-proof glass). `prime_tnt(pos, fuse, blast)` lights the TNT block at `pos` as a flint and steel does, its fuse `fuse` ticks (at most 1200): with `blast` it blows up as any TNT, without it vanishes when its fuse runs out, for the mod to `explode` it itself where `primed_tnt(id)` (its centre and the ticks left, `None` once gone) says it is; it returns the TNT's id, `None` where there is no TNT. `set_chest_team(pos, team)` keeps the chest (or any block that holds items) at `pos` for the team `team` of `players.set_team`: a player of another team, or of none, no longer opens it, and `None` gives it back to everyone; false for a cell that holds no such block, or past 256 chests kept at once; never saved. `set_blast_shields(regions)` is the boxes no blast breaks a block in (32 at most), in place of those before; an empty list lifts them; never saved. `string_zipline(a, b)` strings a zipline cable between the zipline posts at `a` and `b`, as a player's cable does (3 to 48 blocks apart from tie to tie, nothing in the way): true once the cable is there, strung now or already (the world keeps it, saved and sent to the clients like a player's); false where either chunk is not loaded, either cell holds no post, they are too near or too far, or a block stands between them. `set_rail(pos, shape, powered)` lays a rail (a powered rail when `powered`) of `shape` (`RailShape`: straight north-south or east-west, a slope rising east, west, north or south, or a curve joining two sides, north toward -z), whatever was in the cell gone, the rails beside it keeping their shapes (a rail a player places turns them toward it); a powered rail speeds a minecart up while it receives the signal and brakes it without, and is never curved: false for a curved powered rail, or where the world is not loaded. `set_time_of_day(tick)` sets the time of day as `/time set`, `tick` from the start of a day (0 sunset, 6000 midnight, 12000 sunrise, 18000 noon, taken modulo 24 000), at the end of the tick: where the day stands still (`daylight_cycle` off) it stands still there, else the clock jumps forward to the next such tick; the clients are told. `get_block` reads `AIR` (`0xFFFF`) where the world is not loaded; `set_block` returns false there, or for a number that is no block. `find_nearest`: radius at most 24, loaded cells only. `find_in_box`: at most 262 144 cells and 1024 results, in the order of x, then y, then z. `flood_remove`: at most 4096 cells, 6-connected, through the listed blocks only. Arguments above a limit are clamped. `fill(region, block)` puts the block (or `AIR`) in every cell of the box, both corners included, and returns how many it wrote: a cell whose chunk is not loaded is left and not counted. `copy(src, dest)` writes the blocks of the box `src` with its lowest corner at `dest` (air as air, the cells of chunks not loaded left out), the whole box read before a cell is written, so the two may overlap; it returns the cells written. A box of either is at most 32 768 cells (`FILL_CELLS`), else nothing is written and they return 0; a `copy` whose box would end out of the world too. Their cells count toward a quota of the tick (below). A changed block is broadcast and saved like any other |
| `players` | `all()`, `name(p)`, `position(p)`, `nearest(from, radius)`, `count_item(p, item)`, `take_item(p, item, count)`, `give_item(p, item, count)`, `tell(p, message)`, `account(p)`, `party(p)`, `teleport(p, to)`, `health(p)`, `set_health(p, health)`, `set_damage_immune(p, immune)`, `set_hunger(p, food)`, `clear_inventory(p)`, `clear_ender_chest(p)`, `mode(p)`, `set_game_mode(p, mode)`, `set_spawn(p, at)`, `set_team(p, team)`, `team(p)`, `equip(p, item)`, `respawn(p)`, `look(p)`, `held(p)`, `off_hand(p)`, `open_trade(p, mob, offers)`, `enchant(p, item, enchantment, level)`, `accessories(p)`, `set_accessory(p, slot, item)`, `lock_accessories(p, loadout)`, `unlock_accessories(p)`, `recharge_moves(p)`, `set_glyphs(p, glyphs)`, `set_ether(p, ether)`, `portals(p)`, `clear_portals(p)`, `parries(p)`, `air_moves(p)` | `parries` counts the hits its guard met, a shield's or a weapon's (back to 0 after 255): a weapon's guard lets half the damage through, so a count that changed as the health fell tells a guarded blow. `position` is the centre of the body; its floor is the block the player is in. `count_item` counts the 36 slots of the inventory and the accessory slots (not the off hand nor the armour); `take_item` takes from them in that order, lent accessories included, and returns how many it took. What `give_item` finds no room for falls at the player's feet. `tell` writes a chat line. `account` is the player's uuid on the hub, as `8-4-4-4-12` hex digits, `None` on a server not in hub mode. `party` is the group of the network (`/party`) the player is in, a key the same for every member of the group on the server, `None` for a player in no group, a bot, off the network, or in the first seconds after it came (the hub is asked every 2 s): the kit of the mini-games puts a group in one team (`Ctx::party_teams`, `docs/MINIGAMES.md`). `teleport` puts the feet at `to`, still (as `/tp`); false for a player not connected or a point out of the world. `health` is 0 (dead) to 20; `set_health` clamps to 20, leaves a dead player dead, and 0 kills as a fall out of the world (not in creative). `set_hunger` sets the food, clamped to 20, the saturation never above it. `clear_inventory` empties it, armour and off hand included, never the accessory slots: a player's own accessories are not lost to it, and the accessory functions below handle those slots. `GameMode` is `Survival`, `Creative` or `Adventure` (neither breaks nor places). `set_spawn(p, Some(feet))` is where the player respawns, in place of its bedroll and of the world's spawn, until it leaves; `None` gives them back. `set_team(p, Some(name))` puts the player in a team (a name cut to 64 bytes): the players of a team do not hurt each other, by blows nor arrows, whatever the rule `pvp`, which, off, keeps every player from hurting another; `None` or an empty name takes it out of its team, and so does its leaving; teams are never saved. `equip(p, item)` puts one piece of armour on the player, in the slot of its piece, or an accessory: wings on its back, a grapple or a rune in its active slot, a passive accessory (the ice axes) in its first free open passive slot, else its first one (nothing more if it already wears it); what was worn there goes to the inventory, or falls at its feet without room (a lent accessory it replaces is gone instead); false for a player not connected or dead, or an item that is neither. `respawn(p)` brings a dead player back where it respawns (`set_spawn`, else its bedroll, else the world's spawn), as its click on Respawn does: its death screen closes and `player_respawned` follows; false for a player not connected or alive. `tell_lang(p, text)` writes a chat line of the language files (below). `recharge_moves(p)` gives back at once all that the moves of the air spend, in the air too: the fuel of the Rocket Boots, the charges of the Gust Bellows, the air jump of the Gust Anklet, the air dash of the Dash Bracer and its cooldown, the flaps of the wings and the wall-kicks (Overload's energy crystals); the server's movement state reaches the client with its next snapshot; false for a player not connected or dead. `launch(p, velocity)` adds `velocity` (blocks a second) to the player's, the sum at most 50 (`LAUNCH_SPEED`), and lifts it off the ground if it goes up; nothing for a dead or flying player or a NaN. The ground stops a slide at once, so a launch that goes along the ground needs some lift. `add_effect(p, Effect, level, ticks)` gives a status effect as a potion does (`Swiftness`, `Slowness`, `JumpBoost`, `Poison`, `Burn`, `Weakness`, `Strength`, `Regeneration`, `Healing` at once, `NightVision`, `WaterBreathing`, `FireResistance`): the level 1 to 4, at most 72 000 ticks (an hour), a stronger one replacing a weaker, the same keeping the longer. Each level of `JumpBoost` raises a jump by half a block, and a fall that much further hurts nothing. `clear_effects(p)` takes them all away, as milk. `set_cooldown(p, item, ticks)` (at most 72 000; 0 ends it), above. `set_build_zones(p, Some(regions))` lets the player break and place blocks, pour liquids and light fires inside the boxes only (128 at most, the others dropped), refused on the server and predicted so by its client, with no flicker; `Some(&[])` nowhere, `None` anywhere its game mode lets it. Kept until it leaves, never saved. `teleport_facing(p, to, yaw, pitch)` is `teleport` and turns its camera: `yaw` in degrees, 0 toward -z, 90 toward -x; `pitch` positive down, held within 89. `set_slot(p, slot, item, count)` puts `count` of the item (at most a stack) in a slot of the inventory, 0 to 35 (the hotbar is 0 to 8), or in the off hand, 36 (`players::OFF_HAND_SLOT`), what was there gone; a count of 0 empties it; false for a slot, an item or a player there is not. `select_slot(p, slot)` selects a slot of the hotbar, 0 to 8. `look(p)` is the way the player looks, a vector of length 1 from its eyes (0.8 over `position`), as its client last sent its camera: where a thing it throws goes. `held(p)` is the item in the player's main hand, `None` for an empty hand or a player not connected; `off_hand(p)` the item in its off hand, the left one (slot 36). A change reaches the player's client with its next update, at the end of the tick `open_trade` opens the trade screen of the villagers between the player and any mob, with the mod's offers (`TradeOffer`: an item and its count paid, an item and its count given; the first 6), titled with the mob's name: each offer clicked is made as often as the player can pay, none runs out, the mob earns nothing. It ends as a villager's does (the screen closed, the player dead or 5 blocks away, the mob gone), and an empty list ends it; false for a player not connected or dead, no such mob, or an item of no item or a count of 0. `enchant(p, item, Enchantment, level)` puts `Sharpness`, `Protection`, `Efficiency`, `Power` (bows) or `Knockback` at `level` (at most 3; 0 takes it away) on every stack of `item` the player carries, the armour it wears included, keeping their wear and their other enchantments: the upgrades of a team (Bed Wars). It returns how many stacks it changed, 0 for a player not connected or an item that cannot carry it. The accessories (`docs/rfcs/accessories.md`): `accessories(p)` reads the six slots (`WornAccessories`: `back`, `active`, the four `passives`, how many passive slots are open, and whether they are `locked`), `None` for a player not connected. `set_accessory(p, slot, item)` puts one item in an accessory slot (`players::BACK_SLOT` 0, `ACTIVE_SLOT` 1, `PASSIVE_SLOT` 2 to 5), or empties it with `None`, locked or not: the item must fit, an accessory of the slot's kind in an open slot that no other passive slot holds; what the slot held goes to the inventory (or the feet), or is gone when it was lent; false, nothing changed, for a player not connected or dead, or what does not fit. `lock_accessories(p, &loadout)` lends a game's loadout and locks the slots: the player's own are set aside, each item of the loadout is worn (wings on the back, a grapple or a rune in the active slot, the passive ones from the first passive slot), the passive slots it fills are opened whatever the player's harness buckles, and the player can neither take one out nor put one in (click, drag, keys, use in hand) until `unlock_accessories(p)` gives its own back, or until it leaves the server: a save always holds the player's own accessories, never the lent ones. Called again, it replaces the lent loadout, the own ones still aside; an empty loadout locks the slots empty; false, nothing changed, for a loadout with an item that is no accessory, two for the back or the active slot, more than four passive ones or one twice. The lock is checked in the shared inventory simulation, so the client predicts it and shows a padlock on each slot. The kit of the mini-games lends its games' loadouts itself (`Settings::loadout`, `docs/MINIGAMES.md`). `set_damage_immune(p, true)` shields a player from the blows of the others (a spawn shield): no health lost, no push, no stun, the blow shown as stopped; arrows, blasts, falls and `set_health` still count; off with `false`, kept until the player leaves, never saved. `set_glyphs` sets the glyphs of the wizards a player knows by their names (`fire`, `wall`, `frost`, `storm`, `blink`, `bloom`, `lift`, `gust`), in place of those it learned, the novice fire and gust always known: a game gives every glyph for a round and an empty list takes them back after (they are saved with the player, as a tablet's); false for a name that is no glyph. `set_ether` sets its ether, 0 to 150, its staff rested. `air_moves(p)` reads the moves of the air as the engine has them (`AirState`): `on_ground`, `velocity` (blocks a second), `slamming` (dropping in a slam of the Anvil Heels, until it lands), the counts of the slams landed, the gusts of the Gust Bellows blown and the air jumps of the Gust Anklet made (each wrapping past 255: a mod that polls them each tick sees each one), and `gusts_left`, the whole charges of the Bellows left; `None` for a player not connected. The engine sends a mod no event of them: The Pit reads a slam landed from its count, and gives a hit of its combo back with `recharge_moves`. `clear_ender_chest(p)` empties the player's ender chest, the chest of its own that every ender chest block opens (never saved): a game gives a new one each round. `portals(p)` lists the portals the player placed with its portal gun, none, one or two, the blue first (`PlacedPortal`: `orange`, the `anchor` block, the lowest of the six it lies on, and its `facing`, `(0, 1, 0)` for one on a floor): a game sees where they are and counts the shots that open one (The Chambers). `clear_portals(p)` closes both, as an emancipation grid does, gone at the end of the tick for every client; whether it had one. A block of the flag `portal_proof` (`docs/reference/content-format.md`) takes no portal, so a map decides where they open. |
| `mobs` | `spawn(kind, at)`, `remove(mob)`, `count(kind, around, radius)`, `hatched(mob)`, `health(mob)`, `position(mob)`, `pin(mob, pinned)`, `ride(mob, player)`, `tame(mob, owner)`, `owner(mob)`, `summon_boss(at)`, `touched_by(mob)`, `launch_fireball(owner, at, velocity, life)`, `fireball(mob)` | `spawn` puts the feet at `at`; none where the world is not loaded, or for a projectile or the boss. `count` leaves out the mobs hatched from a spawn egg, and `hatched` is where one was put, its feet (`None` for a mob that came another way): the pack's mod keeps it around that point, out of its populations, as the Abyss's does with its creatures. A guardian spawned so keeps to where it came and is the mod's: no blow ends it (its health stays at 0) and no bar of its own shows, so the mod removes it once beaten (the kit's `BossFight` reads 0 as beaten). `health` is the points left and the most it has (`MobHealth { health, max }`), `position` the middle of its body; both `None` once it is gone. `ride` seats the player on the mob as its right click does: a minecart or a boat with a free seat, or a saddled steed it owns; true once it is seated, already or now, false for a player not connected or dead, no such mob, or no seat for it. A sneak gets it off, and a teleport too. `tame(mob, Some(player))` makes a connected player the owner of a mob of a pack kind (or of a tameable animal), saved with it and sent to the clients, which burst hearts over it; `None` untames it and gets its riders off; false for no such mob, a kind it cannot be, or a player not connected. `owner` is the owner's name, `None` for a wild mob. A tamed pack kind with `mount: true` (a `Flyer`) is a flying mount: `ride` seats its owner at the reins (seat 0), anyone else behind it (seat 1), and refuses everyone while it has no owner; its rider flies it as the shared simulation does a horse, predicted by its client (`docs/rfcs/mobility.md`). A mod hands its right clicks to `ride` itself (`on_use_mob`), as the Abyss's does with its wyverns. `summon_boss` brings the Ember Mother, standing at `at`, in a world with no lair of hers (a void world, the network's): she sleeps until a player comes within 36 blocks, then fights as in her lair around that spot, calling her Cinderlings, with more health for each player near; beaten, she leaves her loot and is gone, with none of the lair's victory; `remove` sends her away with the Cinderlings she called. None in a world with a lair, where her ground is not loaded, or while she is already there. A summon is a spawn of the quota; the bar is the mod's (`client.set-boss-bar`, or the kit's `BossFight::summon`). `pin(mob, true)` pins a mob where it stands, as a host or a shopkeeper (the lobby's hosts): it no longer walks, falls or flees, neither the players nor the other mobs push it, a blow does not knock it back, and it only turns to face the nearest player within 8 blocks; `pin(mob, false)` gives it back its kind's behaviour. False for no such mob, a projectile or the boss. A pin is not saved with the world: a mod pins its mobs again after a restart (the kit: `Host::pin_mob`). `launch_fireball` throws a fireball of `owner` centred at `at`, at `velocity` in blocks per second (120 at most): a projectile every client draws in flight at the real-time rate, which flies straight and bursts on the first block or player it meets (never its owner for its first 3 ticks, nor a player who takes no damage), or where it is after `life` ticks (a minute at most); `None` for an owner not connected, where the world is not loaded, a velocity not finite, or past the spawns of the quota. It breaks and hurts nothing itself: the mod reads `fireball(mob)` each tick (`FireballFlight { at, burst }`, kept a second after the burst) and makes its blast (`world.explode`), as Bed Wars does; it is lost, `None` with no burst, once its owner leaves or it falls out of the world or of the loaded chunks (the kit: `Host::launch_fireball`, `Host::fireball`). `touched_by` is who last touched an orb of ether (the kind `ether_orb`, the ball of The Orb, which nothing hurts and every spell, blow, blast and body pushes) and how many ticks ago, `None` for another kind or an orb no player touched |
| `bots` | `spawn(name, at)`, `spawn_habitant(name, at, HabitantLook, quiet)`, `remove(bot)`, `is_bot(p)`, `all()`, `order(bot, Orders)`, `status(bot)`, `say(bot, text)`, `set_style(bot, Style)`, `style_of_skill(skill)`, `exact()`, `standing()` | Players with no connection that a mod adds to fill a game (`server/src/bots.rs`). `spawn` adds one named `Bot <name>` (16 characters at most, a number added when the name is taken) with its feet at `at`, in the game mode of the world and a skin of the game: its id, or `None` past 64 bots. `spawn_habitant` adds a **habitant**, a bot that looks like a player in all a player sees: named `name` exactly, which must be a name an account could have (3 to 20 letters, digits or `_`) that no player of the world has, whatever the case, in the skin `look.skin` of the game (0 to 11), with the level `look.level` before its name and the Workshop title `look.title` under it, sent as an account's (`network::party`); the chat says it joined (unless `quiet`, for one that was there already) and that it left when `remove` takes it away, as of a player, and `/list` names it. `Err` says why not: `a name is 3 to 20 letters, digits or _`, `the name is taken`, `no skin of the game has this index`, `no more bots`. A bot, habitant or not, is a player as the others are to `players` and the rules (health, inventory, teams, deaths and respawns, which the hooks get), the clients see it join and move, but it has no account, nothing is sent to it, it is not saved and it holds no place on the hub; it is never in `player_joined` nor `player_left`, and `is_bot` is true of it, for the rules that keep rewards to the players. `order(bot, Orders { goal, direct, sprint, look_at, attack, strike, mine, place, jump, sneak, slide, use_item, use_accessory, slot, facing })` gives it what to do until the next order (`standing()` stands still): its feet go to `goal` along a way the server searches with the pathfinding of the mobs (steps of a block jumped, drops of three at most, no doors), sprinting or not; it strikes `attack` once within 3 blocks of its eyes, walking to it when it has no goal; it holds its button on the block `mine`, or lays the block in its hand in the empty cell `place` against a solid block next to it, each within 4.5 blocks; it looks at `look_at` otherwise, else toward `facing` (a yaw and a pitch in degrees, as `teleport_facing`), else where it walks. `slide` holds the key of the slide and roll (sprinting forward on the ground it slides, a jump in it is the long jump), `use_item` the button that uses the item in hand (a right click: a bow drawn while held and shot when let go, a food, a mod's item), pressed once it looks within a few degrees of `look_at`, `use_accessory` the key of the accessory of the active slot (a grapple, a rune), and `slot` picks the slot of the hotbar it holds; with these the moves of The Skyway are a bot's. The server makes of the orders the input a client would send, simulated with the players' (the same moves, blows, breaking and placing), through a **hand** like a person's, of the bot's `Style`: a change of mind (another target, block, action or slot, a goal or a point to look at that jumps a few blocks, a facing that turns far) takes effect after a reaction time drawn around `reaction_ms`, the rest (a goal or a point that moves a little, `jump`, `sneak`, `sprint`, `direct`, `slide`) at once; the camera turns at `turn_speed` at most, goes `overshoot` past its target and settles in `settle_ms`, aims `aim_error` degrees beside a new target and corrects it, and shakes by `shake` degrees; the keys of the moves go down and up unevenly, and a beginner's fingers slip off them now and then (`skill`); a bot standing with nothing to do makes `fidget` gestures a minute (looks around, hops, crouches, scrolls the hotbar and back); a dead bot respawns by itself after `respawn_min_ms` to `respawn_max_ms`. A new bot plays as an average player (`style_of_skill(0.5)`: 260 ms, 3.75 degrees, 10 %, 185 ms); `exact()` takes the hand away (orders at once, the camera straight on its point, the keys exact, no gesture, a respawn after a second), for a game that needs a machine. The chance of the hand is the bot's own, seeded with its id: the same orders give the same inputs. A block is broken or laid only once the ray of the camera meets it, and an attack always ends up striking. `say(bot, text)` makes it say `text` in the chat as a player who typed it: the line under its name, kept in the history, sent to every player and to the mods' `chat`, under the same limit of 5 messages in 10 seconds (one past it is dropped), at the end of the tick; false when `bot` is no bot or `text` is empty or longer than 256 characters. `status(bot)` says whether it `arrived` (no goal, or at it; not while it has yet to react to a new goal), is `stuck` (it wanted to move and has not for half a second: it jumps and searches again) or found `no_path` (it walks to the nearest cell found). `remove` takes it away. The kit of the mini-games uses them for its option Bots (`docs/MINIGAMES.md`) |
| `scenery` | `set_label(id, label)`, `set_portal_film(id, film)`, `set_mob_interactable(mob, prompt, color)`, `set_block_interactable(pos, prompt, color)`, `set_player_frozen(player, ms)` | What the clients draw in the world for every player: floating labels, portal films, marks on what is used, players shut in ice; below |
| `movers` | `clock()`, `lead()`, `spawn(cells, path)`, `set_path(mover, path)`, `set_cells(mover, from, cells)`, `remove(mover, at)`, `position(mover, tick)`, `squeezed(since)` | Groups of blocks off the grid that glide and push the players; below |
| `maps` | `info(name)`, `place(name, at, turns)`, `reset(placement)`, `bounds(placement)`, `mark(placement, name)`, `pending(placement)`, `forget(placement)` | The saved maps of the pack; below |
| `client` | `play_sound(name, at, volume)`, `play_sound_for(player, name, volume, pitch)`, `show_title(player, title, subtitle)`, `show_title_lang(player, title, subtitle)`, `set_sidebar(player, title, lines)`, `action_bar(player, text)`, `action_bar_lang(player, text)`, `set_waiting_room(player, room)`, `set_waiting_room_options(player, room, options)`, `set_round_intro(player, intro)`, `set_round_hud(player, hud)`, `set_round_results(player, results)`, `set_round_series(player, series)`, `set_boss_bar(player, bar)`, `set_spectating(player, players)`, `set_camera_shot(player, shot)`, `set_shop(player, shop)`, `lang(key, args)`, `lang_line(key, args)` | A sound is a file of the assets (`abyss/seal_open` is `sounds/abyss/seal_open.ogg`), heard by the players within 48 blocks; a name is `[a-z0-9_/]`, and a client logs an unknown one once. A title shows a few seconds in the upper part of the screen; a text that is a key of the language files is translated, any other shown as it is. `set_sidebar` shows a panel on the right of the screen, halfway down: the title over the lines, at most 15 lines of at most 40 characters (the title too), cut past them, shown as they are (a title that is a key of the language files is translated); a line made by `lang_line(key, args)` (it starts with U+001F, `"\u{1F}key\u{1F}arg0\u{1F}arg1"`) is instead a text of the language files, each argument translated when it is a key too, which each client translates and then cuts to 40 characters, the server cutting it only to 512 bytes; it stays until it is set again, and no lines take it away. The server sends a panel only when it differs from the one the player was last sent, so a mod may set it at every tick; it forgets it when the player leaves. `action_bar` shows a line of at most 80 characters over the hotbar for 3 seconds, translated as a title; an empty text takes it away, and a timer sends it again at least every 3 seconds. `set_waiting_room` shows the waiting room of a mini-game (`WaitingRoom`: its title, its `WaitingPlayer`s with their name and whether each is ready, whether the player is, the seconds of the countdown) in place of the side panel, with a Ready button that runs `/start` and a Back to lobby one that runs `/lobby`; `None` takes it away. The title, translated as a title's, and the names are cut to 40 characters, the players to 32, and the server sends a room only when it changed, as a panel. `set_waiting_room_options` is the same, with the options of the rules of the round under the players (`WaitingOption`s: an `id`, a `label` and its `value` now, each translated as a title's, cut to 40 characters; 8 at most): a click on one, or the key of its rank (the first five, Y, U, I, K and H by default; give a game no more, so that each has its key), runs `/option <id>`, which the mod answers (the kit of the mini-games gives it its next value, `docs/MINIGAMES.md`). `play_sound_for` plays a sound to the player alone, as the interface's, at a volume of 0 to 1 and a pitch (its speed) of 0.5 to 2. The lines of the side panel, its title and the action bar take colour tags, whose characters are not counted (below); `show_title_lang` and `action_bar_lang` take texts of the language files. The ceremony of a round (`docs/MINIGAMES.md`) is three more, each taken away by `None` and sent only when it changed: `set_round_intro` the card that opens it (`RoundIntro`: title and goal cut to 80 characters, up to 5 `IntroRule`s of an item's icon and a text of 40 (a game's three, and the featured mode's on the lobby's cards), the beat of the countdown, 0 the start), `set_round_hud` the bar at the top (`RoundHud`: a clock and values of 16 characters, whether it runs out, up to 6 `HudEntry`s of a label of 40, a colour `0xRRGGBB`, whether it is the player's and whether it is out, an objective of 80), `set_round_results` the results (`RoundResults`: the title, the `Verdict`, up to 8 `ResultRow`s of a placement, a name and a stat of 40, a score of 24 and a colour, the shards credited, how many chose to play again of how many, whether the player did, the seconds left), with Play again (`/again`) and Back to lobby (`/lobby`) buttons. Their texts are translated as a title's. `set_round_series` shows a series of rounds under the bar at the top and on the results (`RoundSeries`: the rounds of the series at most, `best_of`, the round played, up to 6 `SeriesSide`s of a label of 40, the rounds won, a colour `0xRRGGBB`, whether it is the player's and whether it took the series (`won`), and whether it is `over`); while it goes on, the results have no Play again and tell when its next round begins. `set_boss_bar` shows the bar of a boss at the top of the screen, under the bar of a round when one shows (`BossBar`: its `title`, a `LangText`; its `fraction`, 0 to 1, a NaN 0; its `colour`, `Braise`, `Givre` or `Neutral`; and whether the `music` of the bosses plays meanwhile), in place of the bar of a boss near; `None` takes it away, and it is sent only when it changed. `set_spectating` tells a player it watches a round (out of it, in a gallery, a spectator) and whom its camera may follow (`WatchedPlayer`s, those still in play: an id, a name cut to 40 characters, a colour `0xRRGGBB`; 16 at most): its camera follows the first of them, turning about it with the mouse, and its clicks go through them, a free camera that its movement keys fly and its own eyes, its body standing still meanwhile, a line at the bottom of the screen naming whom it follows; `None` gives it its own eyes back, and it is sent only when it changed (the kit sends it from `Game::in_play`, `docs/MINIGAMES.md`). `set_camera_shot` plays a shot of the camera to a player (`CameraShot`: its `subject`, a `CameraSubject`, half a turn about a place (`Orbit` of a `CameraOrbit`: its `centre`, `radius` and `height`), a way through `CameraKey`s (where the camera is, `at`, and the point it looks at, `look_at`; 64 at most, eased in and out, one holding it still), a turn about `Players` or about the `Ghosts` of playbacks (64 at most) from in front of the first; its `seconds`, brought into 0.5 to 30; and its `caption`, a `LangText`, none when its key is empty): its camera leaves its eyes for the shot's, in black bands, its body staying where it is and still moving; its jump key skips it, and the results of a round wait until it ended; `None` ends it, a point out of the world or not finite is `None`, and it is sent only when it changed (the kit sends the intro's and the winners', `docs/MINIGAMES.md`). `set_shop` shows the shop of a game (`Shop`: its `title`, the `command` its offers run, 1 to 32 characters of `a-z0-9_-`, up to 8 `ShopTab`s of a name, an item's icon and up to 27 `ShopOffer`s, and whether it `open`s): a screen of tabs of cards, each offer's goods and their count, its name, a line under it (drawn enchanted when `enchanted`, the gem and the tint of a slot of the inventory), its name, a line under it (`note`) and its cost, an item and its count, green when the player has it, red otherwise; a click on a card it can pay, or the key 1 to 9 of a card of the tab shown (1 to 9, 0, - and = for the first twelve; Tab or the arrows then Enter past them), runs `/<command> <id>`, which the mod answers (it takes the cost and gives the goods itself). A shop not `open` updates the one the player has open and opens nothing; Escape closes it; `None` closes it, and it is sent only when it changed, or when it opens. Each call is a message of the quota |
| `terrain` | `seed()`, `surface_height(x, z)`, `sea_level()`, `bottom()`, `reserved()` | Pure functions of the seed and the settings of the world, the same in a gameplay mod, from its `init` on, as in its worldgen. `reserved()` is the boxes of what the engine builds once in the world (the lair of the Ember Mother, in a world with dungeons: 36 blocks across its centre, from 36 under its ground to 18 over it), both corners included; a worldgen keeps away from them |
| `rules` | `get(name)`, `set(name, value)`, `get-number(name)`, `set-number(name, value)`, `get-choice(name)`, `set-choice(name, value)` | The rules of the world, `/gamerule`'s: `pvp`, `hunger`, `mob_spawning`, `natural_regen`, `fall_damage`, `item_drops`, `keep_inventory` (off by default: on, the dead keep their inventory and experience), `daylight_cycle`, `weather`, and one per family of moves (`rules::MOVES`), which the shared simulation then never does, for the client nor the server: `sliding` (the slide, its long jump and the roll), `mantling` (a ledge climbed), `wall_kicking`, `gliding` (the wings), `flapping` (the flaps, the Storm Wings' dash, the Veil Wings' hover, a flying mount's wingbeats), `grappling` (the chain grapple), `ziplining` (the ziplines), `bouncing` (the bounce mushrooms), `blinking` (the ether runes), `climbing` (the ice axes), `rift_pearls` (the rift pearls thrown), `air_jumping` (the Gust Anklet's air jump), `rocketing` (the Rocket Boots' thrust), `slow_falling` (the Down Cape's slow fall), `charged_jumping` (the Spring Soles' charged jump), `slamming` (the Anvil Heels' slam), `gusting` (the Gust Bellows' gust), `dashing` (the Dash Bracer's dash), `jetpacking` (the jetpack's thrust and dampeners), `magnetising` (the magnetic boots' hold), `blast_breaking` (off, a blast breaks no block, but still hurts and lights the TNT), and `drilling` (off, the drills dig nothing and ask for no power); all but `keep_inventory` on in a new world, which keeps them when it is saved. `get-number` and `set-number` read and set the rules that hold a number: `rift_pearl_damage` (the points of health a rift pearl takes from its thrower, 5 by default) and `rift_pearl_cooldown` (the ticks between two pearls of a player, 20 by default) and `fall_damage_percent` (how much a fall hurts, in percent of the game's, 100 by default; The Pass sets it higher). `get-choice` and `set-choice` read and set the rule that holds a word: `combat`, how the players fight with their weapons, `crossed` (crossing blades, the default, `docs/rfcs/combat.md`) or `classic`. The kits of the official network set those of their game (`docs/rfcs/mobility.md`). `set` returns false for a name of no rule. The mod reads its change at once; the server takes it at the end of the tick, in the order of the packs, and the world follows it from the next. A change of an operator reaches the mods at the end of its tick. `init` may set them |
| `ghosts` | `record_start(p)`, `record_last(p, ticks)`, `record_stop(p)`, `info(ghost)`, `time_near(ghost, at)`, `play(viewers, ghost, start_tick, PlayOptions { color })`, `play_at_speed(viewers, ghost, start_tick, options, speed)`, `play_replay(viewers, ghost, start_tick, options, speed)`, `stop(playback)`, `forget(ghost)` | The ghosts of the races, and the replays of the moments of a round; below |
| `network` | `instance()`, `queue(p, game)`, `to_lobby(p)`, `set_phase(phase)`, `set_phase_max(phase, max)`, `report(results)`, `report_stats(results, stats)`, `profile(p)`, `games()`, `save_ghost(ghost, course, account, time_ms)`, `load_ghost(course, account)`, `start_night(p)`, `open_screen(p, screen)`, `set_hall(plinths)`, `season()`, `habitants_policy()`, `report_habitants(ids)`, `bench()` | The official network, on a server the hub runs as its lobby or a game instance; `bench()` is true on the bench of the mini-games, whose hub is the server's own (`docs/MINIGAMES.md`, The bench); below |
| `log` | `info`, `warn`, `error` | Lines of the server's log, as `Mod <pack>: <message>`. A panic goes there too, with its place, before the call traps |
| `state` | `to_bytes(value)`, `from_bytes(bytes)` | `postcard` over `serde`; see State |

The types are those of the contract: `BlockPos`, `Vec3`, `Region` (both corners included),
`MobId` (two halves, `hi` and `lo`), `PlayerId`, `BlockId`, `ItemId`, `MobKind`, `GameMode`,
`LangText`.

**Colours.** A line of the side panel, its title, and the action bar colour their parts with
tags of a fixed palette (`crates/rc_core/src/markup.rs`): `{ember}`, `{gold}`, `{frost}`, `{green}`,
`{red}`, `{grey}` and `{white}`. A tag colours what follows it, up to the next; `{/}` goes back
to the colour of the line: `"{ember}Braise{/} 3 - 2 {frost}Givre"`. Anything else between braces
is text. The limits of a line (40 characters, 80 for the action bar) count what it reads, not its
tags, and a cut never splits a tag.

**Texts of the language files.** `client::lang(key, &[args])` makes a `LangText`: a key of the
game's language files (`assets/lang/*.ron`) and its arguments, which each client shows in its own
language, its `{0}`, `{1}`... replaced by the arguments in order (`{0:<8}` pads the value with
spaces to 8 characters, `{0:>8}` before it, to align a column). `show_title_lang`,
`action_bar_lang` and `players::tell_lang` take them (the action bar's colour tags work in a
translated text too). A key the files do not have shows as it is, its arguments put in. The
mini-games' keys are added to the files of the game, in English and French.

**What a mod gives is checked.** A position past 30 000 000 blocks from the origin on an axis
(`WORLD_EXTENT`) is out of the world: a cell there is not loaded, a box is cut at it, and
`find-nearest`, `drop-item`, `spawn` and `play-sound` at such a point, or at a point that is not
finite (a NaN), do nothing, as do `teleport` and `set_spawn`. `drop-item`, like `spawn`, needs loaded ground. A sound's volume is
clamped to `0..=1`, a NaN to 0. A point of `walk-to` or `fly-to` farther than 128 blocks from
its mob on an axis (`INTENT_REACH`) is brought back to 128 blocks; a `locate` answer out of the
world is "No <place> was found". The contract
itself is `crates/modapi/wit/modapi.wit`, package `rustcraft:modapi@0.3.0`; a mod built for
another version fails to load (`built for another version of the mod API: run just build-mods
<pack> (<error>)`).

**The official network.** The interface `network` is bound on every server, and works on a
server of the official network only: one the hub runs with `--realm` as its lobby or as an
instance of a game (`RealmConfig::kind`). Elsewhere `instance()` is `None` and every other call
returns `Err("unavailable")`. Nothing waits for the hub in a tick: a call checks what it can at
once and returns `Err(why)` (the player is not connected or has no account, a place was already
asked for it, the results were reported already, the phase or the results of a lobby, 64 requests
already waiting), or `Ok(())` once the request left for a thread. Its answer comes on a later
tick, at the end of the simulation (`mods::network_system`), to the export that registered
`on_network` (without it, the answer is dropped, and a placed player is still sent):

| Call | What it does | Answer |
|---|---|---|
| `instance()` | `Some(InstanceKind::Lobby)` or `Some(InstanceKind::Game(id))`; `None` off the network | at once |
| `queue(p, game)` | asks the hub a place for `p` in an instance of `game` (`POST /v1/network/queue`) | `queue_result(p, outcome)` |
| `to_lobby(p)` | asks a lobby for `p` (`POST /v1/network/lobby`), from a game or the lobby | `queue_result(p, outcome)` |
| `set_phase(phase)` | tells the hub the phase of this game instance, `Waiting`, `Playing` or `Ending`, with the players connected at the call (no bot nor habitant) (`PUT /v1/network/phase`): the hub sends players only to an instance waiting and not full | none; a failure is logged |
| `set_phase_max(phase, max)` | `set_phase`, with the most players the round takes now (`max_players` of the request, optional on the wire), when an option of the waiting room lowers it: the hub sends no more there than the lower of it and its catalogue's `max_players`, and goes back to the catalogue's at the next start of the instance. The mini-games' kit calls it with `Settings::max_players`. A hub older than the field ignores it, and a server that calls only `set_phase` leaves the catalogue's | as `set_phase` |
| `report(results)` | the results of the round (`GameResult { account, placement, won, score, time_ms }`, `account` as `players::account` writes it, which the mod keeps since a player may have left), once per round: once per start of the server, and once more after each `set_phase(Waiting)` that follows a report, when the instance plays again (`POST /v1/network/results`, with the round's number, the hub refusing a round whose one before was not reported) | `report_result(Ok(credits))`, the coins (shards) of each account (empty when the hub had them already), or `Err(why)` |
| `report_stats(results, stats)` | `report`, with the stats of the round (`RoundStat { account, name, value }`: a name of 1 to 32 of `a-z` and `_`, an account of the results, 8 by account at most), which the hub's trophies and challenges read (`docs/MINIGAMES.md`, "Progression"); `report` is it with no stats | as `report`; the server also hands the progression of each player (experience, trophies, challenges) to its results |
| `profile(p)` | the coins, rounds and wins of `p` (`GET /v1/network/profiles/{account}`) | `profile_result(p, Ok(NetworkProfile))` or `Err(why)` |
| `games()` | the network's catalogue, with the players (the habitants reported included) and instances of each game and the rounds reported in the last 7 days (`rounds_week`) (`GET /v1/network/games`) | `games_result(Ok(Vec<GameInfo>))` or `Err(why)` |
| `save_ghost(ghost, course, account, time_ms)` | keeps a ghost the server holds on the hub, as a run of `account` on `course` of the instance's game, a game instance only (`PUT /v1/network/ghosts/{course}/{account}`); below | `ghost_saved(course, account, Ok(SavedGhost { best, course_record }))` or `Err(why)` |
| `load_ghost(course, account)` | asks the hub for the best run of `account` on `course`, or for `None` the course's record (`GET /v1/network/ghosts/{course}/{account\|record}`); `Ok(request)`, a number of the request | `ghost_loaded(request, Ok(Some(LoadedGhost { ghost, account, name, time_ms })))`, the ghost held by the server now; `Ok(None)` when the hub has none; or `Err(why)` |
| `start_night(p)` | starts a Game Night for the group of `p`, as its `/night` (`docs/MINIGAMES.md`): an error when `p` is not connected or has no account | none: the hub answers in its chat, the leader alone starting one |
| `open_screen(p, screen)` | opens a screen of the network for `p`, as its command: `profile` (`/profile`), `rivals` (the profile on its Carnet des rivalités) or `workshop` (`/workshop`, `docs/MINIGAMES.md`): an error when `p` is not connected or has no account, or for another screen | none: the screen opens once the hub answered |
| `set_hall(plinths)` | shows the Hall of Records (`docs/MINIGAMES.md`) on `plinths` to every player of the lobby, in place of those before: `Plinth { at, yaw, slot }`, the feet of the statue, the way it looks in degrees (as `teleport_facing`), and `HallSlot::GameRecord(game)` or `HallSlot::Crown(rank)` (0 the last crowned); the server asks the hub at once and every minute after; an empty list takes the statues away; an error off the lobby of the network, past 16 plinths or for one not finite | none: the statues stand once the hub answered |
| `season()` | the week of the season of the network running (`docs/MINIGAMES.md`, "Seasons"): `Some(SeasonWeek { number, week, featured })`, the season from 1, its week from 1 to 6 and the id of the featured mode of the week, whose rounds the hub credits with twice their experience, as the hub last told it; `None` off the network and while no season runs. A mod only shows it: the hub counts the experience | at once |
| `habitants_policy()` | the hub's policy for the habitants of this server (`docs/reference/architecture/habitants.md`): `HabitantPolicy { enabled, population_factor, excluded }`, the admins' switch, the factor of the number of habitants the server would run (0 to 3) and the personas it must not run (those another server runs, and those whose name an account has), as the hub last answered a report. The first call of it or of `report_habitants` starts the reports; until the hub answered, and off the network, the default: enabled, 1, none excluded | at once |
| `report_habitants(ids)` | tells the hub the personas (`crates/habitants`) of all the habitants this server runs now, at each change: the server sends them at once when they changed, and again every 30 seconds (`PUT /v1/network/habitants`), and the hub forgets them 90 seconds after the last report. The hub counts them among the players of their game in `games()`, and keeps them from the policy of the other servers; nothing off the network | none; the answer is the next `habitants_policy()` |

`QueueOutcome` is `Sent`, `Starting`, `Full` or `Failed(why)`. When the hub gives a place, the
host sends the player there itself (`PendingTransfers`, with the hub's connect token): the mod
sees neither an address nor a token, and is told `Sent`. When the instance still starts (202),
the host is told `Starting` once, and asks again by itself every 2 seconds, 30 times at most
(`PLACE_TRIES`), while the player is connected; then `queue_result` comes once more, with how it
ended (`Failed("no instance was ready in time")` past the tries). A place is asked once at a time
per player: another `queue` waits for the last `queue_result`. A player who leaves is forgotten:
its request stops, and nothing is told. The phases and the results go in order through one
worker, sent again while the hub cannot be reached (3 and 5 times); a 409 `already_reported` is
taken as sent. The calls carry the realm's token (`Authorization: Realm`), never shown to the
mod. A reload keeps the requests running and the results sent.

```rust
fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
    network::queue(player, &args[0])?;
    Ok("Looking for a game...".into())
}

fn queue_result(&mut self, player: PlayerId, outcome: network::QueueOutcome) {
    match outcome {
        network::QueueOutcome::Sent => {}
        network::QueueOutcome::Starting => players::tell(player, "A game is starting..."),
        network::QueueOutcome::Full => players::tell(player, "Every game is full"),
        network::QueueOutcome::Failed(why) => players::tell(player, &why),
    }
}
```

**Ghosts.** A race can be run against a ghost: the way of a player, recorded by the server and
played again to chosen players as that player's model, see-through and tinted with a colour
the mod picks (the Braise `0xFF6A1A`, the Givre `0x5FE1FF`), with no collision and no shadow,
"Ghost: Alice" over it (in first person too). `ghosts::record_start(p)` takes a sample of the
player at the end of each tick from this one (the centre of its body to a 32nd of a block, its
look to a 256th of a turn, whether it is on the ground, sneaking, flying, swimming or seated,
whether it swings its arm, used a hand, was hurt, draws a bow or sprints, and what it holds in
each hand and wears, kept once each by the names of the items), 10 minutes at most
(`MAX_GHOST_TICKS`, 12 000); `record_stop(p)` adds where it stands now (not, for `record_last`, when it
was just teleported away) and keeps the samples as a ghost, by its id: a run stopped on the finish line
ends there. The server holds 64 ghosts at most (the oldest that nothing plays goes first) until it
stops or `forget`; `info` gives the name, the ticks and the size of a ghost's encoding (about 7
bytes a tick, 25 KB for 3 minutes, 128 KB at most, `server/src/ghosts.rs`; a ghost of the first
encoding, kept on the hub before, reads with nothing held and no blows). `play(viewers, ghost, start_tick, options)`
plays it to at most 16 players, the others seeing nothing: its sample `start_tick` at the end of
this tick, then one a tick, which their clients ease between, so that a race whose clock starts
on the tick of `play(.., 0, ..)` runs beside the ghost as it ran (a negative `start_tick` holds
it on its first sample that many ticks). At its end the ghost stands on its last sample 2
seconds, then goes; `stop` takes it away at once. Each `play` is a message of the quota.
`record_last(p, ticks)` records as `record_start` does but keeps the last `ticks` samples alone
(1 to 6000), the older dropped as it goes, and `record_stop` keeps them with where it stands now:
the seconds before a moment, for its replay. `play_at_speed(.., speed)` plays a ghost at `speed`
ticks of it a tick (0.1 to 4, not finite 1): at 0.5 in slow motion, twice as long, each frame
eased between two samples, standing at its end 2 seconds as `play`; it is a message of the quota
too. `play_replay(.., speed)` plays it as `play_at_speed` does, as the replay of a moment of a
round: the player drawn as itself, not as a ghost (opaque in its skin, its name over it, what it
held in each hand and its armour, its arm striking at its blows and the uses of its hands, a red
flash at each hurt; nothing collides with it, nothing aims at it), and the blocks around its way
drawn as they were. While anything is recorded, the server keeps the blocks changed in the world
for a minute, with the block before each; a replay sends its viewers alone the blocks within 16 of
the box of its way that changed since its first sample shown, as they were then (16 384 at most),
then each change as the replay reaches its tick, those after its last sample (a floor the game
cleared once the round was decided) never, and the blocks as they are once it ends or is stopped:
its viewers see the floors of Collapse and the bridges of The Pass as they were, while the world
of the server never changes. The mobs and the arrows in flight are not replayed. It is a message
of the quota too.
`time_near(ghost, at)` is the ghost's time, in milliseconds from its start, at its sample nearest
to `at` (within 8 blocks): at a checkpoint, against the player's own, it is the gap that the
mini-game kit words "+1.2 s" (`ghost::gap`, `docs/MINIGAMES.md`). The ghost of a player keeps its
name and skin (a custom skin is not kept on the hub: a connected player of its name shows its
own, else the built-in skin of the ghost). **On the hub**, a game instance keeps the best run of
each account on each course of its game (`network_ghosts`, one row per game, course and account,
a slower run does not replace a faster): `network::save_ghost` sends a held ghost with its time,
`network::load_ghost` brings one back into the server, an account's or the course's record, so
that a player races its friend's ghost while the friend is away, on any instance of the game. A
course is 1 to 64 of `a-z`, `0-9`, `_`, `-` and `.`, starting with a letter or a digit.

```rust
fn tick(&mut self, now: u64) {
    if self.started == Some(now) {
        // the race starts: record the runner, and play it the friend's ghost
        ghosts::record_start(self.runner);
        let tint = ghosts::PlayOptions { color: 0x5FE1FF };
        self.playback = ghosts::play(&[self.runner], self.friend_ghost, 0, tint);
    }
}

fn finished(&mut self, elapsed_ms: u64, account: &str) {
    if let Some(ghost) = ghosts::record_stop(self.runner) {
        let _ = network::save_ghost(ghost, "main", account, elapsed_ms);
    }
}
```

**Saved maps.** A pack keeps rooms, arenas and decors built in the game as files of its folder,
`maps/<name>.ron` (a name is 1 to 64 of `a-z`, `0-9`, `_` and `-`), which its gameplay lays in
the world. An operator saves one with `/savemap <name> <x1> <y1> <z1> <x2> <y2> <z2>`: the box
between the two corners, both included (`~` for where it stands, as `/tp`), every chunk of it
loaded and at most 2 097 152 cells (`MAP_CELLS`), written to `saved_maps/<name>.ron` of the
server's game folder, from where it is copied into the pack. The file is RON, read by
`server/src/world/saved_map.rs`:

```ron
(
    version: 1,
    size: (13, 6, 13),
    // the blocks of the map: 1 is the first, 0 air
    palette: [(block: "polished_slate"), (block: "oak_stairs", facing: Right), (block: "water", level: 3)],
    // cells named by hand: where the players come in, where the boss stands
    marks: {"enter": (6, 1, 2), "boss": (6, 1, 6)},
    // runs of (count, cell) over x, then z, then y, from the lowest corner
    cells: [(28, 1), (9, 0), (1, 2)],
)
```

A block is named as in the content files, with its facing (`Front`, `Right`, `Back` or
`Left`; `Front` by default) and, for a liquid, its level (how far from its source; 0 by
default). A file
with another version, a block the content has not, runs that do not fill the box or a mark out of
it is refused, with why. `maps::place(name, at, turns)` lays the map with its lowest corner at
`at`, turned by `turns` quarter turns (0 to 3, a turn taking its north, -z, to the east, +x,
with the facing of its blocks), and returns its placement: the cells of loaded chunks are
written at once (air as air), and each other chunk of the box gets its part when it loads,
generated or read back, before it is sent (`pending` is the chunks still waiting); on a server
that writes nothing (`--ephemeral`), a chunk forgotten far from the players gets it again when it
is generated anew. A placement
made in `init` is laid once the world is there. `reset(placement)` puts the map back as it was
saved, writing only the cells that differ (a block broken, placed, a door opened), and returns
how many; the chunks not loaded get it again as they load. `mark(placement, name)` is a mark
turned and in the world, `bounds` the box the map fills, `forget` lets the placement go (the
blocks stay). `info(name)` reads the size and the marks of a map without placing it. A placement
lasts while the server runs, and a pack keeps 64 at most (`PLACEMENTS_PER_PACK`). The cells of
the maps a pack places or resets count toward a quota of the tick (below): past it, the call
returns `Err`. The kit of the mini-games wraps it as `Arena` (`docs/MINIGAMES.md`).

```rust
// the arena where the boss fights, laid when the mod starts, put back before each round
let arena = maps::place("arena", BlockPos { x: -6, y: 63, z: -6 }, 0)?;
let lair = maps::mark(arena, "boss").expect("the arena marks its boss");
let written = maps::reset(arena)?;
```

**Scenery.** The interface `scenery` sets what only the clients draw, seen by every player of
the server, those who join later included (the server keeps it for its world and sends it whole
at the join, then each change): `None` takes an entry away, and setting one as it is sends
nothing. Each call is a message of the quota of the tick.

- `set_label(id, Some(&Label { pos, text, color, size, max_distance, subtitle }))`: a text
  floating at `pos` (the centre of its line), always facing the camera, in the pixel font, unlit
  (readable at night) with a dark outline and a shadow, its top lighter, `size` blocks tall (a
  line of the font, from 0.1 to 16; 2.5 for the title of an islet), seen from `max_distance`
  blocks (1 to 256) and fading out over its last quarter. `text` and `subtitle` (a line half as
  tall under it, whiter) are texts of the language files, shown in each client's language. `id`
  is the mod's name for it (64 bytes at most); 256 labels a pack.
- `set_portal_film(id, Some(PortalFilm { min, max, color, style }))`: a film of light filling
  the box from `min` to `max` (in blocks, corners in any order, sides cut to 64), its normal the
  thinnest axis of the box: translucent, lit by itself, animated, with layers seen behind it
  that move as the eye does, a glow where it meets its frame, motes of light drifting about it
  and a low hum within 14 blocks. `style` is its look, tinted by `color`: `Ember` (rising fire
  and sparks), `Frost` (crystal facets that glint, snow), `Aurora` (ribbons of light), `Verdant`
  (drifting leaves and spores), `Prism` (bands of the rainbow that bend with the view), `Abyss`
  (a vortex and stars far behind), `Storm` (churning clouds and lightning) or `Gold` (spinning
  coins of light). With the shaders off it keeps its look, flatter. 64 films a pack.
- `set_mob_interactable(mob, Some(&prompt), color)` and `set_block_interactable(pos,
  Some(&prompt), color)`: a mob or a block a right click uses. A small diamond of `color` bobs
  above it, seen from 32 blocks; when the crosshair is on it within reach (a blow's reach for a
  mob, 5 blocks for a block), it glows (a halo and a pool of light about a mob, its faces for a
  block) with an outline of `color`, its diamond lights up, and a hint shows under the
  crosshair: `[Right click] <prompt>`, the prompt a text of the language files. The mark of a
  mob goes when the mob does. 1024 marks a pack, mobs and blocks together. The mark only shows:
  the right click still reaches the mod through `on_use_mob` or `on_use`.
- `set_player_frozen(player, Some(ms))`: the player drawn frozen for `ms` (60 000 at most) from
  when each client is told. It is shut in a block of ice that glows, its edges bright enough to
  be seen across a room, crystals jutting from it and frost drifting off it; its body stands
  stiff and pale. Frost rushes in with a chime as it freezes; over its last second the ice
  shakes and flickers, then shatters into shards with the sound of breaking glass. Its own
  player sees frost close in over its screen, which flashes and clears as the ice breaks.
  `None` shatters it at once: call it when the player thaws, leaves or the round ends, or a
  freeze of the same `ms` later sends nothing. Only a look: the mod holds the player itself
  (`lock_accessories`, `set_damage_immune`...). 256 players a pack.

A pack's scenery goes when its mod is disabled, unloaded, or reloaded: a mod sets it again from
its `init` (or `load_state`), as it does its saved maps.

**Movers.** The interface `movers` (`shared::world::movers`) spawns groups of blocks off the
grid: a wall that sweeps an arena, a door that slides, a platform that carries. A mover is its
cells (`MoverCell`: a block at a cell from its origin, 64 blocks away at most, 4096 cells) and
its path (`MoverKey`s: where its origin is at a real-time tick, 64 keys at most); it glides in a
straight line from key to key, waits at the first before it and at the last after it, and is
there from its first key. Every client draws it gliding, and the movement of every player, the
client's prediction as the server's, walls it as blocks and pushes the player out of its way at
the tick each input is simulated at: a push is predicted, never corrected. A player in a hole of
a mover but for its edge (0.15 of a block) is slid through rather than pushed, one standing on a
mover is carried, and one pressed by a mover walks 15 % slower. The paths are keyed in the
server's real-time ticks, `clock()`, 60 a second (not `world::now`, 20 a second); a change
should start `lead()` ticks from now at the earliest (250 ms), the time every client needs to
know of it before it plays it. `spawn` returns its number, none for an empty path, a cell out of
reach or of no block, or a world holding 256 movers. `set_path` puts a new path in place of the
keys from its first key's tick on, those before kept: start it where the mover is then
(`position(mover, tick)`). `set_cells` changes its cells from a tick on (a door that opens).
`remove(mover, at)` ends it at a tick, now at the earliest; it is forgotten two seconds later.
`squeezed(since)` lists the players a mover of the mod pushed into a block or into another
mover from a tick on, within the last two seconds (`Squeeze`: the tick, the player, the mover):
poll it from `tick`. A mod reaches only the movers it spawned. The Wall's walls are movers
(`games/wall/mod/gameplay`).

**Adding to the contract.** 0.3.0 (the events of the players and of the blocks, the new
functions of `players`, `rules`, `command-for-all`, then `client.set-sidebar`,
`client.action-bar`, `client.set-waiting-room` and `client.set-round-intro`, `set-round-hud`, `set-round-results`, the worldgen's `veil`, then the interface `network` and `on-network`) is
the version of the official network's lots: those that follow it (the side panel and the action bar, the interface `network`, the
teams of the combat between players, `players.equip` and `players.respawn`, the waiting room, the ceremony of a round, the interface `ghosts` with
`network.save-ghost` and `load-ghost`, the interface `maps` with `client.set-boss-bar`,
`mobs.health` and `mobs.position`, then `players.open-trade` and `mobs.summon-boss`, then
`client.set-spectating` and `set-camera-shot`, `ghosts.record-last` and `play-at-speed`, the
interface `scenery`, `client.set-waiting-room-options` and `set-round-series`,
`ghosts.play-replay`, then `client.set-shop` and `players.enchant`, then the levels of the
liquids a worldgen's `generate` gives, then `players.accessories`, `set-accessory`,
`lock-accessories` and `unlock-accessories`, then `mobs.pin`, then the interface `bots`, then `players.off-hand` and `content.item-light`, then `network.set-phase-max`, then `bots.set-style`, `style-of-skill`,
the orders `slide`, `use-item`, `use-accessory`, `slot` and `facing`, `bots.say`, `registry.on-chat` with the export `chat`, and `bots.spawn-habitant`, then `players.set-glyphs`, `players.set-ether` and `mobs.touched-by`, then `world.set-chest-team` and `players.clear-ender-chest`, then `players.portals` and `clear-portals`, then the worldgen's `zone-gravity.weightless` and its `zones` asked without a well, then the interface `movers`, then `players.air-moves`, then the worldgen's `vault` and `bodies`, then its `solar`) add to it without
changing the version, while nothing of
it is released. An import is a function of an interface (or a new interface, imported by the
world `gameplay`), implemented by `HostState` in `server/src/mods/host.rs` (its trait generated from the WIT in
`crates/rc_modhost`) and re-exported by a
module of the SDK (`crates/modapi/src/lib.rs`). An export is a function of the world
`gameplay`: it needs a default method of `Gameplay`, its glue in `crates/modapi/src/gameplay.rs`
and its line in `gameplay!`, and the host calls it only for what the mod registered (a function
of `registry`), so that a mod that does not use it pays nothing. Every addition is documented
here and exercised by the probe pack (`server/tests/mods_hooks.rs`); every pack is then built
again (`just build-mods`), since a component lists every export of its world.

## Worldgen

A crate named `worldgen` implements `Worldgen` and exports it with `worldgen!`. It sees `log`,
`content` and `terrain` only: the live world is out of its reach, by its types. The Abyss's,
`server/tests/fixtures/packs/shaft/mod/worldgen/src/lib.rs` (its `init` cut where `// ...` says):

```rust
impl Worldgen for Shaft {
    fn init() -> (Self, Vec<Region>) {
        let site = common::site(terrain::seed(), terrain::surface_height);
        let ([x0, y0, z0], [x1, y1, z1]) = common::region(&site);
        // ...
        (shaft, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let at = |chunk: i32, offset: usize| chunk * 16 + offset as i32;
                    let id = match common::cell(
                        &self.site,
                        at(chunk.x, x),
                        at(chunk.y, y),
                        at(chunk.z, z),
                    ) {
                        Cell::Keep => continue,
                        Cell::Air => AIR,
                        Cell::Rock(Stratum::Drizzle) => self.slate,
                        Cell::Rock(Stratum::Glass) => self.glassrock,
                        Cell::Seal => self.seal,
                        Cell::Lamp => self.lamp,
                        Cell::Nest => self.nest,
                    };
                    let index = cell_index(x, y, z);
                    if cells[index] != id {
                        cells[index] = id;
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

rustcraft_modapi::worldgen!(Shaft);
```

The rules:

- **Pure.** `generate` must be a function of the seed and of the chunk alone: the same chunk is
  the same wherever and whenever it is made. Each thread that generates chunks runs its own
  instance, so a value kept between calls is a cache at most. Never read a clock or a random
  source (the SDK offers none). The server fixes WASI's for a worldgen (its random bytes come
  from the world's seed, its clocks stand at 0), but what reads them unasked is a trap:
  `std::collections::HashMap` and `HashSet` seed their hasher from WASI, so never let the
  order they iterate in decide a block. Iterate a `BTreeMap` or a `Vec`, or use a fixed hasher.
- **Regions.** `init` returns the boxes of blocks whose chunks the pack changes; `generate` is
  called only for the chunks that meet one. An empty list is every chunk: avoid it.
- **Cells.** The 4096 cells of the chunk at `chunk` (in chunks), as the engine made them, indexed
  by `cell_index(x, y, z)`, `(x * 16 + y) * 16 + z`, each in `0..16` from the chunk's lowest
  corner; `AIR` where there is no block. Return whether any changed. Where a number changed, the
  engine writes that block facing front; the other cells keep their direction and level. A
  number of no block is left as it was, and told once.
- **Liquids.** A cell of water or lava is a source unless `cells.set_level(index, level)` gives
  it a level: 1 to 7 for a liquid that flows away from a source on the ground (a level more a
  cell, as far as 7 for water), `FALLING_LEVEL` (8) for one under a liquid. The engine reads the
  levels once the numbers are written; a level given to a cell of no liquid, or over 8, is left,
  and told once. A generated chunk schedules no flow: what a worldgen lays stays as it is until
  a block near it changes, so it lays what the flow would leave (the flow's rules:
  `shared/src/world/liquid.rs`), or the flow changes it then. A source with air beside it
  spreads, one with air under it pours: a waterfall is falling water (`FALLING_LEVEL`) under a
  cell of level 1 beside a source that rests on something, landing on a liquid whose cell under
  the fall is falling water too (the Abyss's falls, `assets/content/abyss/mod/common`).
- Packs run in the order of their names, each on what the one before left.
- **Surface.** A worldgen that lowers the ground (a shaft, a crater) says so with `surface(x, z)`:
  the height of the surface block of the column once its chunks are changed, `None` (the
  default) where it is the engine's. The server asks it at load, at the middle of each square
  of 8 by 8 columns over the x-z box of the regions (at most 128 by 128 squares, within 2000 ms
  of their own after `init`), and sends the result, the pack's *sky well*, to each player who
  joins: where the chunks above are not loaded, the client lights the column from the sky down
  to that surface instead of the seed's. No animal of the engine is born, nor comes back, in a
  column a well lowered. A `surface` that traps or overruns fails the load, like `init`.
- **Veil.** A worldgen with a sky well may lay a band of clouds in it with `veil()`: `Some(Veil
  { top, bottom, flock })`, heights in blocks, `None` (the default) for none. The server asks it
  once at load, after `surface` and within the same 2000 ms, and sends it with the well. Each
  client draws a sea of clouds over the cells of the well whose surface is under `bottom` and
  over the cells within 6 of them (48 blocks: where they rise out of it, it hides in their
  rock, and it meets the walls and spires around it with no gap of sky): cells of 4 blocks, their tops stepping by 2 within 6 blocks of `top`, a flat underside at
  `bottom`, nearly opaque, faded out at the edge of the render distance, tinted by the hour and
  the weather as the sky's clouds. A camera inside it sees a fog of 0.5 to 10 blocks of the
  colour of those clouds, near white (`#e9eef2`) by day and dark at night, as under water
  (which wins over it). `flock` is how many birds fly over it, at most 256 (the server cuts
  more: a flock flies in a time of the square of its birds, on every client): one flock, a
  wheeling ball that roams over the cells the sea covers, 20 to 110 blocks over `top`, steering
  clear of what rises out of it. A veil is at least 7 blocks deep: where `top` is less than 7
  over `bottom` (the two are taken in either order), the server lowers `bottom` to `top - 7`, so
  that no cloud rises over the `top` asked. The veil holds no block: what the worldgen puts in
  the band is still drawn, inside
  the clouds.
- **Zones.** `zones()` declares vertical cylinders (`Zone`: a column, a radius, a bottom and a
  top), each with a gravity where no gravity crystal's field holds a body (`ZoneGravity::Pull`
  one way, `Outward` away from its axis, or `Weightless`), a `reach` (its chunks seen from
  inside it, as a well's) and a `look`. The server asks them once at load, after `veil`, from
  any worldgen, with a sky well or not, and sends them to the clients. In a `Weightless` zone a
  player weighs nothing and drifts: it keeps its velocity on all three axes (at most 60 blocks a
  second), never stands, falls nor takes fall damage, its walking keys do nothing, a press of
  jump while it touches a block pushes it off along its look, and its gravity stays the one it
  had; dropped items float where they were thrown, arrows fly straight, and no mob spawns there
  (a mob brought in falls as in the world). A zone's `reach` needs a sky well still: a pack
  that lowers no column has its zones' gravity and look, not their reach.
- **Vault.** `vault()` may say that the world's own weight fades with height: `Some(Vault {
  fade_bottom, void_bottom })`, heights in blocks, `None` (the default) for none. Up to
  `fade_bottom` the world weighs whole, from there its weight falls linearly to nothing at
  `void_bottom`, and above it nothing weighs: a player who stops flying there drifts (as in a
  `Weightless` zone), a dropped item floats, an arrow flies straight; down stays down. A
  crystal's field, a body's field and a zone with a gravity keep their own weight over it.
  Mobs, TNT, minecarts and mounts keep the world's whole weight, and no mob is born where the
  world weighs less than whole. The server asks it once at load, after `zones`, and sends it to
  each player who joins; of several packs, the first (by name) that has one gives it. A vault
  whose `void_bottom` is not above its `fade_bottom` is told to the operators and left.
- **Bodies.** `bodies()` declares rounded cubes with a gravity of their own (`Body`: the cell
  at its `centre`, its `half` size in blocks, its `strength`, a share of the world's gravity,
  and its `look`, the block whose map colour paints it from afar), as the engine's sky islets:
  a body standing in its field is pulled onto its nearest face, at full strength up to a block
  over its surface and fading to nothing at 1.6 times its half size, and walks over its edges
  onto the next face. The engine makes none of its blocks: `generate` does, in the pack's
  regions. The server asks them once at load, after `vault`, keeps those of every pack in the
  order of their names, and sends them to each player who joins. A body of a half size not
  over 0 or over 1024, of a strength out of `0.0..=1.0`, of a look of no block or centred
  farther than 2²⁴ blocks along an axis is told to the operators and left.
- **Solar system.** `solar()` declares the space over the world (`docs/rfcs/solar-system.md`):
  the Earth as a ball (`earth`, its radius), left over the height `ceiling` for the open space,
  a ball of the map of radius `edge` around `centre`, over the height `space_floor`; and the
  `planets`, balls with a gravity of their own (as a body's, but round), each with the cell of
  its `home`, where `generate` makes its blocks and where they stay, and its `orbit` around the
  Earth, where one sees it and flies to it: the server takes who comes near it in the open space
  to its home, and back. `air` is the density of the air on its ground, `ground`, `patches`,
  `poles` and `terrain` how it is painted from afar, `planet.<id>` its name in the languages.
  `generate` makes blocks in the open space in the `belt` only, if there is one: ships do not
  wait for the chunks elsewhere. The server asks it once at load, after `bodies`, and keeps the
  first pack's that has one; a system that does not hold together (homes that meet, an orbit
  through the Earth, out of `edge` or under `space_floor`) is told to the operators and left.
- **Floor.** The world's floor is the lowest `min.y` of the worldgens' regions, or the world's
  bedrock (the engine's bottom: -64 in a deep world, 0 in a shallow one) when that is lower: a
  player falls out of the world 50 blocks under it, an item 64. The world remembers the lowest
  floor it ever had, in `<world>/mods/floor.ron`, and keeps it: started again without the pack,
  or with a `worldgen.wasm` that fails to load, its floor does not rise over the players and the
  items kept below it.

## Mob kinds and `think`

A pack defines a kind of mob in its `.ron`, under a name no engine kind has
(`server/tests/fixtures/packs/shaft/shaft.ron`):

```ron
mobs: {
    "glass_moth": (
        name: (en: "Glass Moth", fr: "Phalène de verre"),
        health: 4, size: (0.6, 0.4, 0.6), walk_speed: 1.6, body: Flyer,
        // in the order of the model's animations
        model: "models/animated/GlassMoth.glb", clips: [Attack, Idle, Walk], sounds: "glass_moth",
    ),
},
```

`clips` name the animations of the `.glb` in their order in the file (`GlassMoth.glb` has
Attack, Idle and Walk, in that order); they need `Idle` and `Walk`. `body: Flyer` has no
gravity; `mount: true`, on a `Flyer`, makes a tamed one a flying mount (`mobs::tame`). The fields
are in `docs/reference/content-format.md`, Mobs.

A pack kind has no engine behaviour at all: the engine never spawns, breeds, tames, leashes or
grazes it (its mod may tame it, `mobs::tame`). It has health, takes blows, drops its `drops`, and is saved with the world; a world
loaded without its pack leaves its mobs out, and the log counts them. A spawn egg of its pack
may name it (`spawned_mob: abyss_wyvern`): the mob hatched is saved with the point it was put at,
which `mobs::hatched` gives, for the mod to keep it there, out of its populations, which
`mobs::count` leaves it out of. It has no Codex page, and its death line is a generic one that
names it.

What it does is the mod's: `think` gets the views of the mobs of the kind whose ground is
loaded (`id`, `position`, the centre of the body, `health`, `on_ground`) and returns an
`Intent` for some of them, which the engine carries out every tick until it is told another:

| Intent | What the engine does |
|---|---|
| `Keep` | goes on with what it was told before (as does a mob left out of the answer) |
| `Stand` | stops where it is |
| `Wander` | wanders, as an animal does |
| `WalkTo(point)` | walks there along the way it finds |
| `FlyTo(point)` | a flyer flies there in a straight line at its `walk_speed`, stopped by the blocks; a walker walks |
| `Attack(player)` | goes at the player and strikes in reach with the kind's `strike` |

The points are where the centre of its body goes. Physics, collisions, pushing and pathfinding
stay the engine's. An id of no mob of the kind is ignored. What a mob remembers lives in the mod,
keyed by its id, and so in its state. The glass moth, `server/tests/fixtures/packs/shaft/mod/gameplay/src/moth.rs`
(cut where `// ...` says):

```rust
pub fn think(
    site: &Site,
    moths: &mut Vec<(MobId, Moth)>,
    mobs: &[MobView],
) -> Vec<(MobId, Intent)> {
    moths.retain(|(id, _)| mobs.iter().any(|view| same(view.id, *id)));
    let (lamp, dim) = (block("abyss_lamp"), block("abyss_lamp_dim"));
    mobs.iter()
        .map(|view| {
            let moth = match moths.iter().position(|(id, _)| same(*id, view.id)) {
                Some(index) => &mut moths[index].1,
                None => {
                    moths.push((view.id, Moth::default()));
                    &mut moths.last_mut().expect("pushed above").1
                }
            };
            (view.id, step(site, moth, view, (lamp, dim)))
        })
        .collect()
}

fn step(site: &Site, moth: &mut Moth, view: &MobView, (lamp, dim): (BlockId, BlockId)) -> Intent {
    // ...
    if moth.light.is_none() {
        moth.settled = 0;
        moth.flying = 0;
        moth.light = world::find_nearest(view.position, MOTH_SIGHT, &[lamp]);
    }
    let Some(light) = moth.light else {
        return Intent::Wander;
    };
    // ...
}
```

## State

`save` returns the bytes of what the mod must not forget; `load` gets them back, after `init`,
in a new instance on a reload, or when the server starts. The host keeps them in
`<world>/mods/<pack>.state` at each save of the world. A state is at most 1 MiB. The state of a
disabled mod is neither carried nor saved.

- Keep positions, counts, ids of mobs and players: what stays true across a restart.
- **Never keep a number of the content** (`BlockId`, `ItemId`, `MobKind`): another run, or a
  reload of the content, may number it otherwise. Resolve names in `init` or in the hook.
- `state::to_bytes` and `state::from_bytes` encode with `postcard`. Bytes that do not decode,
  written by another layout of the state, give `None` and a warning (`the state was dropped: it
  does not decode (...)`), and the mod keeps the value of its `init`: change the layout freely,
  at the cost of the state.

The contract's types have no `serde`, so the Abyss saves a copy of its state with them as
plain numbers (`server/tests/fixtures/packs/shaft/mod/gameplay/src/lib.rs`):

```rust
#[derive(Serialize, Deserialize)]
struct Saved {
    keys: [u32; 2],
    strata: Vec<(PlayerId, u8)>,
    moths: Vec<SavedMoth>,
}
```

and a build of the probe whose layout differs from the others, so that a reload to it drops the
state (`server/tests/fixtures/packs/probe/mod/gameplay_v3/src/lib.rs`, cut where `// ...` says):

```rust
#[derive(Serialize, Deserialize)]
struct State {
    version: u32,
    count: u32,
}

impl Gameplay for ProbeV3 {
    // ...
    fn save(&self) -> Vec<u8> {
        state::to_bytes(&State {
            version: 3,
            count: self.0.count,
        })
    }

    fn load(&mut self, bytes: &[u8]) {
        if let Some(saved) = state::from_bytes::<State>(bytes) {
            self.0.count = saved.count;
        }
    }
}
```

## The budget

| Limit | Value | Past it |
|---|---|---|
| Calls of a gameplay mod in one tick | 20 ms in all | a warning to the operators, at most one a minute |
| Average of a gameplay mod | 2 ms per tick over 200 ticks | a warning to the operators, at most one a minute |
| `init`, `load`, `save` | 2000 ms each | a warning to the operators |
| `generate` | 100 ms per chunk | a warning to the operators, once per load of the worldgen |
| The load of a worldgen: its `init`, the `surface` calls of its sky well, its `veil` | 2000 ms in all | a warning to the operators |
| The birds of a `veil` | 256 | cut to 256 |
| Memory | 64 MiB per gameplay instance, 64 MiB per worldgen instance | the allocation fails, and the mod traps |
| State | 1 MiB | refused |

What makes a tick long is mostly the calls of the host, each across the sandbox's edge, and the
work that grows with the round: a name looked up (`item`, `block`, `mob`) is a call of the host,
to look up once; a cell read with `get_block` in a loop over a list that grows (an island being
built, a wall) is read again each tick, where a mod can go on from where it stopped and read the
whole list again now and then; a box read with `find_in_box` on every island in one tick is
better spread over a few ticks. `server::perf::take_mod_times` gives the time of each hook while
the measures are on (`shared::perf::set_enabled`); Skyblock's `bots_pack::skyblock_tick_times`
prints those of a round, tick by tick.

Time never cuts a call nor disables a mod: a call cut in the middle would leave what it changed
half done. A mod that never returns holds its thread (the server's tick, or a thread that
generates chunks), and the log reads `Mod <pack>: a call has run 10 s more without returning;
its thread waits for it` every 10 s.

What leaves the sandbox is bounded too, per pack and per tick. Past a quota the rest of the
tick's is dropped (the call goes on, and the mod is not disabled), and the operators read
`Mod <pack> went past its quota in a tick: <quotas>; the rest was dropped`, at most once a
minute. A longer text is cut, on a character's boundary.

| Quota | Value | Constant (`server/src/mods/host.rs`) |
|---|---|---|
| Messages to players: `tell`, `tell-lang`, `show-title`, `show-title-lang`, `play-sound`, `play-sound-for`, `set-sidebar`, `action-bar`, `action-bar-lang`, `set-waiting-room`, `set-waiting-room-options`, `set-cooldown`, `set-build-zones`, `teleport-facing`, `select-slot`, `set-round-intro`, `set-round-hud`, `set-round-results`, `set-round-series`, `set-boss-bar`, `set-spectating`, `set-camera-shot`, `set-shop`, the five of `scenery` | 128 a tick | `MESSAGES_PER_TICK` |
| Cells of `fill` and `copy` | 131 072 a tick, a box at most 32 768 | `CELLS_PER_TICK`, `FILL_CELLS` |
| Cells of the saved maps placed or reset (the whole box of each, written or not) | 2 097 152 a tick | `MAP_CELLS_PER_TICK` |
| `spawn` | 64 mobs a tick | `SPAWNS_PER_TICK` |
| Dropped stacks: `drop-item`, and what `give-item` finds no room for | 64 a tick | `DROPPED_STACKS_PER_TICK` |
| Lines of `log` written to the server's log | 100 a tick (a worldgen: per chunk) | `LOG_LINES_PER_TICK` |
| A line of `tell`, the answer of a command | 512 bytes | `TEXT_BYTES` |
| A title, the line under it | 256 bytes each | `TITLE_BYTES` |
| A sound's name | 64 bytes | `SOUND_NAME_BYTES` |
| A line with colour tags (side panel, action bar), before its characters are counted | 512 bytes | `MARKUP_BYTES` |
| A text of the language files: its key; its arguments | 128 bytes; at most 8, of 128 bytes each | `LANG_KEY_BYTES`, `LANG_ARGS`, `LANG_ARG_BYTES` |
| A line of `log` | 1024 bytes | `LOG_LINE_BYTES` |

A mod is **disabled** when a call traps (a panic, an allocation refused): its hooks are skipped, its commands and places are no longer its, and its blocks
and mobs stay, inert. A trap keeps what the call had changed of the world: there is no rollback.
The rest of the server goes on. `/reload`, or a save of its own `.wasm` with other bytes,
starts it again.
The limits are the fields of `ModLimits` (`server/src/mods/runtime.rs`), which the tests tighten.

## What the operators read

The lines go to the server's log and to the chat of the operators only, but `Mod <pack>
reloaded`, which every player reads. A line for the operators while none is online is kept for
the first who joins.

| Line | When |
|---|---|
| `Mod <pack> loaded` | at the start (the log only) |
| `Mod <pack> is not built: run just build-mods <pack>` | at the start: `mod/Cargo.toml` and no `.wasm` |
| `Mod <pack>: <file> is older than <source>, one of its sources: run just build-mods <pack>` | at the start, a pack with sources (the log only) |
| `Mod <pack> not loaded: <reason>` | at the start; the pack runs no mod |
| `Mod <pack> reloaded` | a reload of its gameplay or worldgen mod (everyone; once for both) |
| `Mod <pack> not reloaded: <reason>` | a reload that failed; the old instance keeps running |
| `Mod <pack> unloaded: its gameplay.wasm is gone` | a reload (the log only) |
| `Mod <pack>: its worldgen reloaded` | a reload of its worldgen (the log only) |
| `Mod <pack>: the state was dropped: it does not decode (<error>)` | a state of another layout |
| `Mod <pack>: its state is not saved: <reason>` | the save of the world, which keeps the state saved before |
| `Mod <pack> disabled: <reason>` | a trap |
| `Mod <pack> took <x> ms in a tick, over its 20 ms` | the budget of a tick, at most once a minute |
| `Mod <pack> is slow: <x> ms per tick over the last 200 ticks` | the average budget |
| `Mod <pack>: its <call> took <x> ms, over its 2000 ms` | `init`, `load-state`, `save-state` or `worldgen load` over its budget |
| `Mod <pack>: its generate took <x> ms in chunk <pos>, over its 100 ms` | a chunk over its budget, once per worldgen mod |
| `Mod <pack> went past its quota in a tick: <quotas>; the rest was dropped` | a quota of what leaves the sandbox, at most once a minute (`<quotas>` as `128 messages, 100 log lines`) |
| `Mod <pack> went past its quota in chunk <pos>: 100 log lines; the rest was dropped` | the lines of a worldgen, once per worldgen mod |
| `Mod <pack>: its generate gave <n> numbers of no block in chunk <pos>, left as they were` | once per worldgen mod |
| `Mod <pack>: its generate gave <n> levels to cells of no liquid, or over 8, in chunk <pos>, left as they were` | once per worldgen mod |
| `Mod <pack>: <message>` | a line the mod logged (the log only) |

The reasons:

- of a load: `cannot read <file>: <error>`, `<file> is not a component: <error>`, `built for
  another version of the mod API: run just build-mods <pack> (<error>)`, `it is not a worldgen component: <error>`, `its
  worldgen cannot be instantiated: <error>`, the message of a panic in `init` with its place
  (`no block is named <name> (at <file>:<line>:<column>)`), `its worldgen init failed:
  <panic>`, `its worldgen surface failed: <panic>`, `its worldgen veil failed: <panic>`, and
  the registrations above;
- of a state: `its load-state failed: <panic>`, `its state is <n> bytes, over the 1048576
  allowed`, `cannot read <world>/mods/<pack>.state: <error>`;
- of a disabling: the message of the panic with its place, `its save-state failed: <panic>`,
  `its generate failed in chunk <pos>: <panic>`, `the registry is open during init only`.

`/locate <place>` of a mod answers `The nearest <place> is at <x> <y> <z>, <d> blocks away`, or
`No <place> was found`. The chat suggests the commands and the places of the mods that run: the
server tells them at the join, and again when a reload or a disabled pack changes them. A command of a disabled or absent mod is answered as an unknown command
of the game. The Abyss's own lines: `The seal wants <n> more key(s)` and the title `The seal
gives way`; the titles `The Drizzle` (`Torches do not last here`) and `The Glass` (`Something
loves the light`), each shown once to each player; `/abyss` answers `mouth: <open|closed, k/n
keys>, second seal: <...>; moths: <n>, dimmed: <n>`, and `/abyss moth` `A glass moth appears`
(or `no such player`, `no moth could appear here`, `Usage: /abyss | /abyss moth`).

## The game's pack: the Abyss

`assets/content/abyss/` is the pack the game ships: a shaft 400 blocks across somewhere in each
world, from the land down to a lake at y -256. Its first layer is a precipice: an irregular lip
over a sheer, banded wall, a sea of clouds (the Veil, a `veil` of y -40 to -90 with its flock)
out of which leaning needles rise, three rivers falling into it as curtains, and the traces of
those who went down before (the Bornes, the Vire cut in the wall, a broken arch). Its Hanging
Woods (ledges, root bridges, galleries, a hanging forest lit by amber) lie under the Veil. The
design, with its numbers, is `docs/rfcs/abyss-rim-v2.md` for the first layer and
`docs/rfcs/abyss-act1.md` for the rest.

- **`common`** (`mod/common/`) is the whole shape, a plain library with no dependency: a pure
  function of the seed, `site` (where the shaft opens, from the surface heights, the sea level
  and `terrain::reserved()`), `regions`, `column(shape, x, z, ground).cell(y)` and `fill_chunk`. Its
  `worldgen` and `gameplay` are thin wrappers around it: the first fills the chunks and answers
  `surface`, the second answers `/locate abyss`, and carries out
  what the creatures of `common::life` do (pure functions of the shape, the clock `now` and what
  each creature remembers, which the mod keeps in its state): the wyverns nesting on the needles
  and la Vieille guarding le Doigt, the swifts along the wall, the parasols out of the Veil at
  night, and under the Veil the garden tortoises and the weavers. The gameplay plans its shape
  with `Shape::for_life`, which leaves out what only the cells look at (the rivers' lips, the
  Vire, the Bornes, the brackets, the leaning trees, and the terraces, the islands and the roots
  under the Veil): its `init` stays far under its 2000 ms on a loaded server. A walker of the
  Green Deep finds its ground in the world itself (`common::life::deep`: the bands under and in
  the Veil, and a `Probe` of the cells a walker stands on, given by the gameplay).
- **Native tests.** The shape is tested without the game or wasm, in seconds (`just check` runs
  them, in `--release`):

  ```sh
  CARGO_TARGET_DIR=target/mods/abyss cargo test --manifest-path assets/content/abyss/mod/Cargo.toml \
      -p common --target x86_64-unknown-linux-gnu --profile mod-test
  ```

  `mod-test` is for iterating: about 8 s to rebuild after an edit of `common`, against 40 to
  65 s in `--release` (LTO, one codegen unit), and the tests run as fast. Add `-- --ignored
  fill`, in `--release`, on a quiet machine for the gates of the pack's time, five ignored
  timings (a chunk is allowed 100 ms in the game, `generate_ms`):
  `filling_a_thousand_region_chunks_takes_under_two_seconds` (1000 chunks spread over the
  whole region under 2 s, none over 100 ms),
  `filling_a_thousand_wall_chunks_takes_under_a_second_and_a_half` (1000 chunks across the
  wall, the worst case, under 1.5 s, none over 100 ms),
  `filling_a_thousand_chunks_takes_under_two_seconds` (1000 chunks of the woods under 2 s, and
  6400 `surface` columns under 100 ms), `filling_the_needles_chunks_takes_under_a_second`
  (none over 100 ms, le Doigt's canopy chunk included) and
  `filling_the_rivers_chunks_takes_under_a_second` (none over 100 ms). The pack in the real
  server is tested by `server/tests/abyss_pack.rs`, whose ignored
  `the_gameplay_init_takes_under_400_ms` (`-- --ignored init`) loads the gameplay on four seeds
  with an `init` budget of 400 ms.
- **The picture tool.** `cargo run` with the same arguments and `--example preview` (in place of
  `test`) draws the shape of a test site to PNG, top-down slices and vertical sections, one pixel
  a block, in `$ABYSS_PREVIEW` (default `target/mods/abyss/preview/`): the shape is looked at
  before the game is ever run.
- **`surface`.** Its worldgen answers `column(..).surface(terrain::surface_height(x, z))`: the
  highest cell of the column that hides the sky (its water and its hanging forest do not), so
  the sky well lights the shaft down to its lake and its ledges.
- **The plan.** `--example plan`, with a file of the engine's ground that the server's ignored
  test `the_ground_around_the_abyss` writes, prints the key points of a real world's abyss (the
  curtains, the Vire, the Belvédère, the south lip, the needles, the arch, the ledges with their
  bridges and their galleries' mouths) as `places.txt` and the server's tests place them;
  `mod/common/examples/plan.rs` says how.
- **In the game.** `mod/places.txt` lists the places of seed 42 to look at, for the client's
  e2e test of places, whose `pack abyss` line has its solo server run the pack's built mods (and
  `render 28` shows the far wall):
  `UI_SNAPSHOTS=1 RUSTCRAFT_PLACES=$PWD/assets/content/abyss/mod/places.txt
  cargo test -p client e2e::places -- --ignored` saves them in `target/ui-snapshots/`.
  `mod/creatures.txt` shows the creatures under the Veil, each put at a known spot by a
  `summon` line, which sends the gameplay's operator command `/abyss_summon <creature> <x> <y> <z>`,
  or by a `command` line, which sends any command (absolute coordinates) right before the wait
  of the next shot: a creature summoned a second before its picture, or `/gamemode survival`
  to make the player a prey.

## What a mod cannot do

- Run on the client, or have its effect predicted; draw UI, particles or shaders.
- Change vanilla behaviour, or cancel a break, a place, a death or a hit; hook the pickups,
  damage or the use of an item. It hears of the breaks, the places and the deaths only once
  they happened.
- Rely on a stable API: v0.x changes freely, and there is one version at a time, with no
  registry of mods and no signatures.
- Bring its own assets, or send assets to the clients; its names are not namespaced.
- Be written in another language (the contract allows it; nothing is tested).
- Give its mob kinds Codex pages or natural spawning rules.
- Roll back a failed call, or keep the state of a disabled mod.

## Tests

The server's tests that load mods need them built: run `just build-mods` first (`just test` and
`just check` do). A test checks each pack it loads before it starts a server, with
`server::mods::testing::assert_built(<pack folder>)` (`copy_mod`, `copy_pack` and `fixture` do it
for the packs of the tests): it fails at once, naming the pack, the file, the cause and the
command, when a `.wasm` is missing, older than its sources, not a component, or built for
another mod API (its imports or exports are not those of the server), instead of a timeout with
no word of the mod: `Mod lobby: <file> is older than <source>, one of its sources: run just
build-mods lobby`. `server::mods::built::check_built` is the check. The probe
pack, `server/tests/fixtures/packs/probe/`, is the host's test mod: its `/probe` commands loop,
panic, allocate and count, call each import of `players`, `rules` and `network` (`net`, `queue`, `lobby`, `phase`,
`report`, `profile`, `games`), and list the events and the answers of the network it
heard (`/probe events`), and `/probe-open` is its command for all, and its other builds (`gameplay_v2.wasm`, `gameplay_v3.wasm`,
`gameplay_old_api.wasm`...) are the files a test puts in place of `gameplay.wasm`
(`server/tests/mods_*.rs`). The Abyss is tested in `server/tests/abyss_pack.rs`, and its `common`
natively by `just check`.
