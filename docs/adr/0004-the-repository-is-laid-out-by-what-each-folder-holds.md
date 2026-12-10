# 0004. The repository is laid out by what each folder holds; the installed game keeps data/

- Status: accepted
- Date: 2026-12-10

## Context

The root mixed sources, assets, generated folders and deployment files: `data/` held the assets,
the packs of the official network and the built mods; `scripts/` held both the scripts run every
day and generators run once; the three web front-ends, the Dockerfile and the systemd units each
lived beside the product they served. A newcomer could not tell from the root what was code, what
was content and what left the repository for a machine.

## Decision

The repository is laid out as:

- `assets/` the game's assets (graphics, sounds, lang, codex, content packs), the name Bevy and
  game developers expect;
- `games/<pack>` the games of the official network, each a product with its code and content;
- `tools/` what helps to build (`dev/`, `assetgen/`, `xtask/`, `bench-rim/`, `perf-viewer/`);
- `web/` the front-ends (`site/`, `wiki/`, `admin/`);
- `deploy/` what goes from the repository to a machine (`docker/`, `systemd/`, `aur/`, `linux/`);
- `.run/` the game folders of `just play` and the others, ignored by git;
- `docs/` the documentation (`play/`, `tutorials/`, `how-to/`, `reference/`, `rfcs/`, `adr/`).

The source tree is reached through `shared::paths`. A release is not changed: the installed game
keeps `data/` (and `data/network/` for the games) beside `bin/`, so no player's install moves.

## Consequences

- The root says what is where; the CI's path filters follow the folders.
- One release layout for every version: no migration of players' installs.
- The source tree and the installed game name the same things differently (`assets/` and
  `data/`); `shared::paths` and the Justfile's release recipes are where that mapping lives.
- Any branch open across the move had to be rebased by hand: the move was made with every
  worktree empty.
