# Write your first mod

A mod is Rust compiled to WebAssembly: the server loads it, and swaps it for a new build while it
runs, without a build of the game. This tutorial makes a pack of your own with one command,
`/hello`, and one block that answers a right click, then shows the loop that rebuilds it at each
save. It assumes the game builds on your machine ([Build the game](./first-build.md)).

The full reference of what a mod can do (every hook, every module of the API, worldgen, mobs, the
budget of a tick) is [docs/MODS.md](../MODS.md).

## 1. Make the pack

A pack is a folder of `assets/content/`, beside the base game's `rustcraft/`. Make
`assets/content/hello/`, with a manifest, `pack.toml` (its fields:
[Content format](../reference/content-format.md#the-manifest-of-a-pack-packtoml)):

```toml
schema = 1
id = "hello"
version = "0.1.0"
name = { en = "Hello" }
summary = { en = "A first mod." }
category = "ContentPack"
modapi = ">=0.3"
default_enabled = true
requires = [{ id = "rustcraft", version = ">=1.0" }]
capabilities = ["gameplay"]
```

and its content, `hello.ron`: one block whose right click the mod handles (`behaviour:
Scripted`), drawn with a texture the game already has.

```ron
(
    blocks: {
        "hello_bell": (
            name: (en: "Hello bell"),
            like: "stone",
            faces: (all: "GoldBlock"),
            behaviour: Scripted,
        ),
    },
)
```

Names are shared by the game and every pack, so a pack prefixes its own (`hello_`). Check the
content now, before any Rust:

```sh
just check-content
```

## 2. Make the mod's crate

The mod is a cargo workspace of its own in `mod/`, outside the game's (the root `Cargo.toml`
excludes `assets/content`). `assets/content/hello/mod/Cargo.toml`:

```toml
[workspace]
resolver = "2"
members = ["gameplay"]

[workspace.dependencies]
rustcraft-modapi = { path = "../../../../crates/modapi" }

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
strip = true
panic = "abort"

[profile.mod-dev]
inherits = "release"
opt-level = 1
lto = false
codegen-units = 256
incremental = true
strip = false

[profile.mod-play]
inherits = "release"
lto = false
codegen-units = 16
incremental = true
```

A mod is never built in `dev` (the repository's `dev` profile uses Cranelift, which cannot emit
wasm): `release`, `mod-dev` and `mod-play` are the profiles `just` uses. The crate named
`gameplay` builds `gameplay.wasm`. `assets/content/hello/mod/gameplay/Cargo.toml`:

```toml
[package]
name = "gameplay"
version = "0.0.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
rustcraft-modapi.workspace = true
```

## 3. Write the gameplay

`assets/content/hello/mod/gameplay/src/lib.rs`:

```rust
use rustcraft_modapi::prelude::*;

struct Hello {
    rings: u32,
}

impl Gameplay for Hello {
    fn init(reg: &mut Registry) -> Self {
        reg.command_for_all("hello", "/hello");
        reg.on_use(block("hello_bell"));
        Hello { rings: 0 }
    }

    fn command(&mut self, _: &str, _: &[String], player: PlayerId) -> Result<String, String> {
        Ok(format!("Hello, {}", players::name(player).unwrap_or_default()))
    }

    fn use_block(&mut self, event: UseEvent) {
        self.rings += 1;
        players::tell(event.player, &format!("The bell rang {} times", self.rings));
    }
}

rustcraft_modapi::gameplay!(Hello);
```

`init` registers everything the mod handles: `/hello` for every player (`reg.command` would keep
it to the operators), and the right clicks on `hello_bell`. `block("hello_bell")` turns the name
into the number of this process, and fails the load with the name if the content has none.
Every other hook does nothing by default.

## 4. Build it and play

```sh
just build-mods hello        # assets/content/hello/gameplay.wasm, ignored by git
just check-content           # loads the built mod and runs its init against the content
just play
```

Create a new world, then type `/hello` in the chat, and `/give hello_bell 1` to place the bell
and right-click it. An error of the mod is told in the chat of the operators and in the log, and
the server goes on without it.

## 5. Change it while the game runs

```sh
just mod-dev hello           # in a second terminal: rebuilds the pack at each save
```

Change the text of `use_block` and save: a moment later the running game loads the new
`gameplay.wasm` at a tick boundary, without leaving the world. `rings` starts again from 0 at
each reload: a mod that keeps its state across reloads (and in the save) implements `save` and
`load` ("State" in [docs/MODS.md](../MODS.md#state)). `just mod-dev` needs `inotifywait`
(inotify-tools).

## Read a real one

The SDK is `crates/modapi` (package `rustcraft-modapi`): a mod implements the trait `Gameplay`
and exports it with `gameplay!`; every hook but `init` does nothing by default. The heart of the
Abyss's gameplay, from `server/tests/fixtures/packs/shaft/mod/gameplay/src/lib.rs` (cut where `// ...` says):

```rust
use rustcraft_modapi::prelude::*;

#[derive(Default)]
pub struct Abyss {
    /// The keys given to the mouth's seal and to the second one.
    pub keys: [u32; 2],
    // ...
}

impl Gameplay for Abyss {
    fn init(reg: &mut Registry) -> Self {
        reg.on_use(block("abyss_seal"));
        reg.on_random_tick(block("torch"));
        // ...
        reg.command("abyss", USAGE);
        reg.locate_place("abyss");
        Self::default()
    }

    fn use_block(&mut self, event: UseEvent) {
        let site = self.site();
        seals::use_seal(&mut self.keys, &site, event);
    }
    // ...
}

rustcraft_modapi::gameplay!(Abyss);
```

`init` registers everything the mod handles; the host checks each registration against the
content and builds the pack's tables from them. `block`, `item` and `mob` (from
`content::`) turn a name into the number of this process, and panic with the name when the
content has none, which fails the load with that name in the message.

What the click does, `server/tests/fixtures/packs/shaft/mod/gameplay/src/seals.rs`:

```rust
pub fn use_seal(keys: &mut [u32; 2], site: &Site, event: UseEvent) {
    let seal = which(site, event.pos);
    let key = item("abyss_key");
    if event.held == Some(key) && players::take_item(event.player, key, 1) == 1 {
        keys[seal] += 1;
    }
    let wanted = KEYS_NEEDED[seal].saturating_sub(keys[seal]);
    if wanted > 0 {
        players::tell(
            event.player,
            &format!("The seal wants {wanted} more key(s)"),
        );
        return;
    }
    world::flood_remove(event.pos, &[event.block], DISC_CELLS);
    let at = Vec3 {
        x: event.pos.x as f32 + 0.5,
        y: event.pos.y as f32 + 0.5,
        z: event.pos.z as f32 + 0.5,
    };
    client::play_sound("abyss/seal_open", at, 1.0);
    client::show_title(event.player, "The seal gives way", "");
}
```

## Next

- [docs/MODS.md](../MODS.md): how a pack is laid out, the hooks, the API by module, worldgen,
  mobs, state, the budget, and the native tests.
- [Write your first mini-game](./first-minigame.md): the games of the official network are mods
  written with the kit of the mini-games.
- A mod that needs new blocks or items adds them to its pack's `.ron`:
  [Add a block](../how-to/add-a-block.md).
