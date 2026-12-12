# The Rustcraft Launcher

A small egui app (eframe, OpenGL) that installs the builds the CI publishes and runs them:

- it reads `index.json` of the release `nightly-builds` (written by `tools/dev/launcher_index.py`
  after each nightly and each release: `docs/how-to/cut-a-release.md`, "The launcher's index"),
  which lists the stable releases and the nightlies of the last 14 days with their archives,
  sizes, SHA-256, protocol and world format;
- an installation is a track (newest stable, newest nightly, a fixed version, or the build of the
  official server's protocol, read from the hub's `GET /v1/status`) and a game folder (the game's
  default one, its own under `profiles/`, or another installation's);
- it downloads an archive (resumed with `Range`), checks its SHA-256, unpacks it into
  `versions/<version>/`, and runs `bin/rustcraft --game-folder-path <folder>`.

Its files: `~/.local/share/rustcraft-launcher` (`%APPDATA%\rustcraft-launcher`): `launcher.json`,
`versions/`, `downloads/`, `profiles/`, `shared/` (the settings shared by the installations),
`logs/`, `backups/` (worlds copied before a newer format opens them), `cache/`.

## Build and run

A workspace of its own, as `hub/`; the root `.cargo/config.toml` and toolchain apply.

```sh
cd launcher
cargo run                      # the launcher
cargo test
cargo clippy --all-targets
cargo build --release          # what archives.yml builds for each nightly
```

Environment variables, for development and tests:

- `RUSTCRAFT_LAUNCHER_HOME`: its folder instead of the default one (keep your own installs apart);
- `RUSTCRAFT_LAUNCHER_INDEX`: an index at another URL, or a file;
- `RUSTCRAFT_LAUNCHER_HUB`: another hub, or a folder holding `v1/status`;
- `RUSTCRAFT_LAUNCHER_SNAPSHOTS=<folder>`: shows each screen and window in turn, saves a picture
  of each in the folder and quits, to look at the interface. Headless, from the repository:
  `RUSTCRAFT_LAUNCHER_SNAPSHOTS=/tmp/snaps tools/dev/headless.sh 90 launcher/target/debug/rustcraft-launcher`.
  The "download" steps pretend to download the newest nightly of the index, at a steady pace.

On Linux its first start adds a menu entry and an icon to `~/.local/share/applications` and
`icons/`.
