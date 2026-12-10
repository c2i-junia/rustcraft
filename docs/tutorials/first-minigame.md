# Write your first mini-game

The games of the official network (Collapse, Bed Wars, Skyblock...) are mods written with the kit
of the mini-games, `crates/minigame-kit/`. The game says what happens in its round; the kit runs
the rest: the waiting room, the countdown, the intro card, the spectators, the results and the
way back to the lobby. This tutorial writes a small game of last-one-standing and plays it on
the bench, on your computer, without the hub. It assumes you built the game
([Build the game](./first-build.md)) and read [Write your first mod](./first-mod.md).

The reference, with every hook of the kit and the rules of each game of the network, is
[docs/MINIGAMES.md](../MINIGAMES.md).

## 1. Make the pack

A game of the network is a folder of `games/`. Make `games/drop/`, with its manifest,
`games/drop/pack.ron`:

```ron
(
    schema: 1,
    id: "drop",
    version: "0.1.0",
    name: (en: "Drop"),
    summary: (en: "Stay on the floor."),
    category: Minigame,
    modapi: ">=0.3",
    default_enabled: false,
    requires: [(id: "rustcraft", version: ">=1.0")],
    optional: [],
    conflicts: [],
    capabilities: ["gameplay"],
    features: ["minigame"],
)
```

A game defines no block nor item: it has no `.ron` of content. A server runs it only with
`--network-pack drop`, on a void world; a game of Singleplayer never loads it.

## 2. Make the mod's crate

`games/drop/mod/Cargo.toml` adds the kit beside the SDK, with the profiles of
[Write your first mod](./first-mod.md#2-make-the-mods-crate):

```toml
[workspace]
resolver = "2"
members = ["gameplay"]

[workspace.dependencies]
rustcraft-modapi = { path = "../../../crates/modapi" }
rustcraft-minigame-kit = { path = "../../../crates/minigame-kit" }
serde = { version = "1", features = ["derive"] }

# [profile.release], [profile.mod-dev] and [profile.mod-play] as in the first mod
```

`games/drop/mod/gameplay/Cargo.toml`:

```toml
[package]
name = "gameplay"
version = "0.0.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
rustcraft-modapi.workspace = true
rustcraft-minigame-kit.workspace = true
serde.workspace = true
```

## 3. Write the game

The game is a value that implements `Game`; `MiniGame<G>` wraps it into the `Gameplay` of a mod.
`games/drop/mod/gameplay/src/lib.rs`, the first core of Collapse (`games/floor/`):

```rust
use rustcraft_minigame_kit::{Ctx, Game, MiniGame, Settings, Standing};
use rustcraft_modapi::prelude::*;

const SPAWN: Vec3 = Vec3 { x: 0.5, y: 65.0, z: 0.5 };
const FLOOR: Vec3 = Vec3 { x: 0.5, y: 40.0, z: 0.5 };

#[derive(Serialize, Deserialize)]
struct Floor {
    shovel: ItemId,
}

impl Game for Floor {
    fn setup(reg: &mut Registry) -> Self {
        rules::set("pvp", false);
        rules::set("hunger", false);
        let _ = reg; // reg.on_blocks(), reg.command(...) when the game needs them
        Floor { shovel: item("iron_shovel") }
    }

    fn settings(&self) -> Settings {
        Settings::new("Collapse", 2, 6, SPAWN)
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        for player in ctx.alive() {
            ctx.host.teleport(player, FLOOR);
            ctx.host.set_game_mode(player, GameMode::Survival);
            ctx.host.give_item(player, self.shovel, 1);
        }
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        for player in ctx.alive() {
            if ctx.host.position(player).is_some_and(|at| at.y < 10.0) {
                ctx.eliminate(player);
            }
        }
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        ctx.alive().len() <= 1
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        ctx.survival_standings()
    }
}

rustcraft_modapi::gameplay!(MiniGame<Floor>);
```

`mod/Cargo.toml` adds the kit beside the SDK:

```toml
[workspace.dependencies]
rustcraft-modapi = { path = "../../../../crates/modapi" }
rustcraft-minigame-kit = { path = "../../../../crates/minigame-kit" }
serde = { version = "1", features = ["derive"] }
```

- `setup` runs once, when the mod loads: it sets the world's rules and registers what else the
  game needs.
- `settings` names the game, its players (2 to 6 here) and where they wait.
- `on_start` places the players when the round starts, `on_tick` runs each tick, `is_over` ends
  the round, and `results` gives the standings that go to the hub.
- The value is the state of the round: it is `Serialize` and `Deserialize`, so that a reload of
  the mod goes on with the round where it was.

The world of a game is void. Collapse lays its floor with a `worldgen.wasm` of its own
("Worldgen" in [docs/MODS.md](../MODS.md#worldgen)); until yours has one, lay a floor in
`on_start` with `world::fill` before the players are sent there:

```rust
let floor = Region {
    min: BlockPos { x: -8, y: 39, z: -8 },
    max: BlockPos { x: 8, y: 39, z: 8 },
};
world::fill(floor, block("stone"));
```

## 4. Play it on the bench

```sh
just mod-dev drop        # in a terminal: builds the pack at each save, profile mod-dev
just bench drop          # in another: the game, its gameplay.wasm swapped in at each build
```

The bench runs the game in the solo server with a hub of its own on your computer: the queue,
the results and the rewards answer as the hub's would, and a single player may start any round
(`/start`). Change `on_tick` and save: the game swaps the new build in at a tick boundary, with
the round's state, and tells it in a toast. `just bench drop 3` runs a server of the bench and
three clients that join it.

Before a push, `just build-mods drop` builds it in release, as the official network runs it.

## Next

- [docs/MINIGAMES.md](../MINIGAMES.md): the round phase by phase, the trait and the context in
  full, teams, bots, options, and how each game of the network plays.
- Test the game: its rules in a plain `common` crate tested natively, and whole rounds in
  `server/tests/` with a hub of the tests, as `server/tests/floor_pack.rs` does ("Tests" in
  [docs/MINIGAMES.md](../MINIGAMES.md#tests)).
- A game on the official network is listed in the hub's configuration: "Official network" in
  [`hub/README.md`](../../hub/README.md#official-network).
