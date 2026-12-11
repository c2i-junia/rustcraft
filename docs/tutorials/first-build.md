# Build the game

This tutorial takes you from a fresh machine to the game running from its sources, then shows the
few commands that keep the next builds short. It takes a while the first time: Bevy and the other
dependencies are compiled once, from 15 minutes on a fast machine to more than an hour on a
small one. Every build after that recompiles only what changed.

## Install the tools

To build and run this project, you need the following tools and dependencies installed:

### 1. Rust
- Install Rust using [Rustup](https://rustup.rs)
- The repository pins its nightly toolchain (with the Cranelift backend) in `rust-toolchain.toml`: rustup installs it automatically on the first `cargo` command run in the repository, with the `wasm32-wasip2` target the mods are built for. A toolchain installed otherwise needs that target too: `rustup target add wasm32-wasip2`.

### 2. Just
- **Just** is used in this project to manage build. Install it using Cargo:
  ```bash
  cargo install just
  ```
> Note: You can also install Just using your system's package manager.

### 3. cargo-gc (recommended)
- Without it, `target/` keeps every build it ever made (older `Cargo.lock`s, toolchains, flags) and grows by tens of GiB a month. With [cargo-gc](https://github.com/leostera/cargo-gc) installed, the recipes of the `Justfile` and the scripts remove the builds no recent command used (`tools/dev/cargo.sh`):
  ```bash
  cargo install cargo-gc --locked
  ```

### 4. The system packages

Install the required dependencies based on your operating system:

#### Windows
- **Git Bash** is required to ensure the commands in the `Justfile` and scripts run correctly. Download and install [Git Bash](https://git-scm.com/).
- After installation, make sure Git Bash is added to your system's `PATH`. You can verify it by running:
  ```bash
  bash --version
  ```

#### Arch Linux
```bash
sudo pacman -S base-devel mold clang vulkan-radeon vulkan-tools vulkan-swrast
```
- `vulkan-swrast` is the software renderer the UI screenshot tests draw with.
- Replace `vulkan-radeon` with:   
  - `vulkan-intel` for Intel GPUs.   
  - `nvidia-utils` for NVIDIA GPUs.   

#### Ubuntu/Debian
```bash
sudo apt install -y build-essential mold clang mesa-vulkan-drivers vulkan-tools pkg-config libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev libfontconfig1-dev
```
- For NVIDIA GPUs, also install:
    ```shell
    sudo apt install -y nvidia-driver nvidia-vulkan-icd
    ```

#### Fedora
```bash
sudo dnf install gcc gcc-c++ mold clang pkgconf-pkg-config alsa-lib-devel systemd-devel wayland-devel libxkbcommon-devel fontconfig-devel mesa-vulkan-drivers vulkan-tools
```
- `mesa-vulkan-drivers` also provides lavapipe, the software renderer the UI screenshot tests draw with.
- For NVIDIA GPUs, install the driver from [RPM Fusion](https://rpmfusion.org/Howto/NVIDIA) (`akmod-nvidia`).

## Get the sources

```sh
git clone https://github.com/rustcraft-dev/rustcraft
cd rustcraft
```

## Play

```sh
just play
```

`just play` builds the game in the `play` profile, at release speed but quick to rebuild, builds
the mods of the packs first, and starts it with a game folder of its own in `.run/`, so your
installed game and its worlds are left alone. The first run is the long one; after an edit of
the code, the next `just play` takes seconds to a minute.

The commands are recipes of [just](https://github.com/casey/just); `just --list` lists them all.

```sh
just play                    # the client at release speed, quick to rebuild: to play and test
just play-release            # the client as released, for the best frame rate: slow to rebuild

just client                  # the client in debug, with the debug logs of the game
just client 2                # a second client, with its own game folder and name
just server                  # (optional) a dedicated server on port 8000, to test multiplayer

just profile=play client 2   # `client` and `server` in another profile: play or release
```

Two clients and `just server` test multiplayer on one machine: in each client, add the server
`127.0.0.1` on the Multiplayer screen.

## Build a release folder

```sh
just generate-release-folder         # release/: bin/rustcraft, bin/rustcraft-server and data/
./release/bin/rustcraft              # the client
./release/bin/rustcraft-server       # (optional) a dedicated server
```

The folder is laid out as the archives of a release are: `data/` beside `bin/`.

## The mods of the packs

The mods of the packs (`assets/content/<pack>/mod/`, `games/<game>/mod/`) are built to `.wasm`
files beside their pack, which git ignores: `just play`, `just debug`, `just release`, `just test`,
`just check` and the release folders build them first.

```sh
just build-mods              # every pack; `just build-mods abyss` for one
just mod-dev abyss           # rebuilds the pack at each save: a running game loads it a moment later
just check-content           # also loads the built mods and runs their init
```

In a running game or server, `/reload` reads the content files and the mods again. To write one,
follow [Write your first mod](./first-mod.md).

## Keep the builds short

- **Change data, not code, when you can.** Blocks, items, recipes and mobs are `.ron` files in
  `assets/content/`, and the texts are in `assets/lang/`: editing them rebuilds nothing.
  `just check-content` checks the content in a second, and `/reload` loads it into a running
  game ([Add a block](../how-to/add-a-block.md)).
- **Check, do not build, while you write.** `cargo check -p client` (or `-p server`, `-p shared`)
  on the crate you edit is 3 to 4 times cheaper than a build.
- **Test what you changed.** `cargo test -p server --lib <filter>`, `cargo test -p client --lib --
  <filter>`, `cargo test -p shared --lib <filter>` build only what they need; `just test-fast`
  runs everything but the end-to-end tests ([Run the tests](../how-to/run-the-tests.md)).
- **Hot patching.** `just hot` patches the running client at each save of a `.rs` file, with
  no restart ([Hot-patch the client](../how-to/hot-reload.md)).
- **Leave the toolchain alone.** The nightly toolchain, the Cranelift backend for our crates,
  `mold` and the features unified over the workspace are what make the rebuilds short: changing
  `.cargo/config.toml`, the profiles of `Cargo.toml` or the features rebuilds every dependency.
  Never `cargo clean`.
- **Install cargo-gc** (above), or `target/` grows by tens of GiB a month.

What each kind of change rebuilds, in detail, is in "Builds" of [AGENTS.md](../../AGENTS.md#builds).
