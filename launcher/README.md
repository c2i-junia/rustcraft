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

The window: a side bar (the Rustcraft account, the game with its friends online and their Join
button, What's new, Settings), and for the game a header with three tabs: Play (a
picture of the game, the installation to play and the big button, or the download under way),
Installations (a list to search, sort and filter, and the form that makes or changes one) and
Patch notes (a card per version, then its notes). Its look is the web admin's (`web/admin`):
the Brasier palette in `src/ui/theme.rs`, the admin's bevelled buttons and pills in
`src/ui/widgets.rs`, and its fonts, Pixelify Sans and Rubik (`assets/fonts/`, SIL Open Font
License), cut to the Latin letters.

The account (`src/account.rs`, `src/ui/signin.rs`): the block at the top of the side bar opens a
sign-in page over the main area, and so does the first start without an account (never in the way:
"Play without an account" closes it). It logs in (`POST /v1/sessions`) or creates the account
(`POST /v1/accounts`, then shows the recovery code once) on the hub, on a thread, and writes the
session as the game's own `account.ron` (same fields and format as `client/src/account/file.rs`,
a new device key, no certificate: the game asks for one at start) to the shared settings when
they are shared and to the game folder of every installation, so that every game it starts is
signed in. Logging out (the block's menu) tells the hub (`DELETE /v1/sessions/current`) and
deletes every copy, or the shared settings would bring one back.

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
- `RUSTCRAFT_LAUNCHER_HUB`: another hub, or a folder holding `v1/status`; accounts are made on
  it only when it is `https://`, or `http://` to this computer, else on the official hub;
- `RUSTCRAFT_LAUNCHER_SNAPSHOTS=<folder>`: shows each screen and window in turn, saves a picture
  of each in the folder and quits, to look at the interface. Headless, from the repository:
  `RUSTCRAFT_LAUNCHER_SNAPSHOTS=/tmp/snaps tools/dev/headless.sh 90 launcher/target/debug/rustcraft-launcher`.
  The "download" steps pretend to download the newest nightly of the index, at a steady pace;
  the side bar shows a sample account and sample friends; the sign-in steps show the forms with
  sample values, an error, a request under way and a recovery code, and ask no hub.

On Linux its first start adds a menu entry and an icon to `~/.local/share/applications` and
`icons/`.
