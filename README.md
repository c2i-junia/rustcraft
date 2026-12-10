# Rustcraft

A voxel sandbox with survival, an underworld to go down into, and mini-games on its official
server. Written in Rust with [Bevy](https://bevy.org).

[![CI](https://github.com/c2i-junia/rustcraft/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/c2i-junia/rustcraft/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/c2i-junia/rustcraft)](https://github.com/c2i-junia/rustcraft/releases/latest)

![Procedural terrain with rivers, forests, clouds and shaders](./docs/screenshots/terrain.png)

Procedural worlds with biomes, villages, dungeons and caves; survival with hunger, tools, a
furnace, enchantments and hostile mobs; the Abyss, a shaft 400 blocks across down to a boss;
multiplayer on your own server, in a realm, or with friends from a world of Singleplayer; and
mods in Rust compiled to WebAssembly, loaded while the server runs. The whole list:
[what is in the game](./docs/play/features.md).

## Play

Download the game for **Windows** or **Linux** from the
[Releases page](https://github.com/c2i-junia/rustcraft/releases), or on Arch Linux from the AUR
(`paru -S rustcraft-bin`). Extract it and run `bin/rustcraft`; keep `data/` beside `bin/`.
[Install the game](./docs/play/install.md) has the details.

Run a server with one command:

```sh
docker run -d --name rustcraft --read-only \
    -v rustcraft-data:/data -p 8000:8000/udp -p 8001:8001/udp \
    ghcr.io/c2i-junia/rustcraft/rustcraft-server
```

The player guide:

- [Controls](./docs/play/controls.md): every key, and how to change them.
- [Multiplayer](./docs/play/multiplayer.md): servers, realms, inviting friends, the official
  server.
- [Accounts](./docs/play/accounts.md) and [Realms](./docs/play/realms.md).
- [Saves and settings](./docs/play/saves.md): where the worlds and the settings are kept.
- [Run a server](./docs/play/run-a-server.md): ports, options, Docker, operators, bans and the
  whitelist; [command-line options](./docs/play/command-line.md) of the game.

The same in the game: the Codex (F1). On the web: the wiki, in `web/wiki/`.

## Build

Install [Rust](https://rustup.rs) and [just](https://github.com/casey/just) (`cargo install just`),
the system packages of your platform, then:

```sh
git clone https://github.com/c2i-junia/rustcraft
cd rustcraft
just play
```

The first build compiles Bevy and takes a while; the next ones take seconds to a minute. The
packages of each platform, the other recipes (`just client 2`, `just server`, a release folder)
and how to keep the builds short: [Build the game](./docs/tutorials/first-build.md).

## Make things

- [Write a mod](./docs/tutorials/first-mod.md) in Rust, compiled to WebAssembly: new blocks
  that act, commands, mobs, worldgen. The server swaps it in while it runs.
- [Build a mini-game](./docs/tutorials/first-minigame.md) with the kit of the mini-games, and try
  it on the bench without a server.
- [Add a block](./docs/how-to/add-a-block.md), an item or a recipe without recompiling: content
  is data, in `assets/content/`.

## Contribute

- [CONTRIBUTING.md](./CONTRIBUTING.md): the checks, the tests, the commit messages and the
  branches.
- [ARCHITECTURE.md](./ARCHITECTURE.md): the map of the code, and where to look.
- [The documentation](./docs/README.md): every page, for players and contributors.
- [Issues](https://github.com/c2i-junia/rustcraft/issues): bugs, feedback from a game, ideas.
- [SECURITY.md](./SECURITY.md): how to report a vulnerability.

The textures, sounds and fonts and where they come from: [docs/ASSETS.md](./docs/ASSETS.md).
