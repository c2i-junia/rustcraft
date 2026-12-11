# Cut a release

Rustcraft has two channels, and a third planned ([ADR 0008](../adr/0008-nightly-and-stable-channels-first.md)):

| Channel | Version | Built | Who plays it |
|---|---|---|---|
| **Stable** | `0.27.0` (tag `v0.27`) | by hand, from a tag | everyone: the archives, the server image `latest` |
| **Nightly** | `0.27.0-nightly.20261210` | each night, from the newest green commit of `main` | testers: the pre-release `nightly`, the server image `nightly` |
| Preview | `0.27.0-rc.1` | later, from a frozen `release/0.27` branch | once the official server has steady traffic |

A nightly is named after the release it leads to: the version of the workspace with its minor
number raised, and the day it was built. It sorts after the stable release before it and before
the stable release it leads to (`0.26.0 < 0.27.0-nightly.20261210 < 0.27.0`).

## Where the version lives

- The version of the game is the `version` of `[workspace.package]` in the root's `Cargo.toml`, and
  nowhere else: `client`, `server`, `shared` and `rustcraft-game` take it
  (`version.workspace = true`). The other crates are never released and stay at `0.0.0`.
- `cargo xtask version` prints it (`0.26.0`); `cargo xtask version --nightly` prints the
  nightly of today, in UTC (`0.27.0-nightly.20261210`); `--date YYYYMMDD` names another day;
  `--tag v0.27` fails unless the tag is the one of this version, and the version has its page.
- The game's build script (`crates/game/build.rs`, logic in `crates/game/src/version.rs`)
  names the build from three environment variables of the build:
  - `RUSTCRAFT_VERSION`: the version in full, as `cargo xtask version` prints it. It wins over
    the rest; a nightly version makes the channel `nightly`.
  - `RUSTCRAFT_CHANNEL`: `dev`, `nightly` or `stable`. Without it, a debug build is `dev` and
    any other (`play`, `release`) is `stable`, named after the workspace.
  - `RUSTCRAFT_NIGHTLY_DATE`: the day of a nightly built with `RUSTCRAFT_CHANNEL=nightly`
    alone; today in UTC without it. Prefer `RUSTCRAFT_VERSION` in the CI, so that every job of
    one nightly names it alike, even across midnight.
- The dedicated server (`server/src/main.rs`) says `RUSTCRAFT_VERSION` too, else the version of the
  workspace: `rustcraft-server --version`, the first line of its log, its telemetry.
- The main menu shows it at the bottom right (`v0.26 · main@3dd695b`,
  `v0.27.0-nightly.20261210 · main@3dd695b`), and so does Settings > About.

## What's new, in the game

Settings > About (a click on the version of the main menu opens it) shows the notes of the
version, which the game's binary embeds at build time:

- a stable build: the page `docs/releases/<version>.md` (or `docs/releases/archive/`), without
  its title;
- a nightly: every fragment of `changelog.d/`, newest first, one item each;
- a dev build: none, and a line that says so (reading `changelog.d/` at each build would relink
  the game for nothing while iterating).

## Cut a stable release

1. **Check the fragments.** `just xtask changelog` checks every file of `changelog.d/` and
   prints the page the next version would get. Fix a fragment that reads badly now: once
   released, the page is generated and kept.
2. **Assemble the version.** On an up-to-date `main`:

   ```sh
   cargo xtask release 0.27.0 --summary "One or two sentences on what the version is about."
   ```

   It writes `docs/releases/0.27.md`, regenerates `CHANGELOG.md` (the last 5 versions),
   `docs/releases/README.md` and `docs/reference/protocol.md`, sets the version of the
   workspace in `Cargo.toml` and `Cargo.lock`, and removes the fragments it used. It
   creates no commit, no tag and no pull request.
3. **Review and commit.** Read the diff, mainly the new page: it is what players read in the
   game and on the GitHub release. Commit it alone:

   ```sh
   git commit -am "release: 0.27.0"
   ```

   Push it to `main` as any other commit.
4. **Tag**, once the CI of that commit is green. A version whose patch is 0 is tagged with two
   numbers, as the page is named (`v0.27.0` is refused):

   ```sh
   git tag v0.27 && git push origin v0.27
   ```

5. **What `release.yml` does with the tag** (`.github/workflows/release.yml`):
   - `check-version` refuses a tag that is not the one of the workspace's version, or whose version
     has no page in `docs/releases/`, and writes the notes (`cargo xtask notes v0.27`: the page, cut
     when it is longer than GitHub takes);
   - `archives` runs `archives.yml`: `rustcraft-v0.27-linux-x86_64.tar.gz` and
     `rustcraft-v0.27-windows-x86_64.zip` (`tools/dev/generate_release.py`, which refuses an archive
     that lacks a binary, a license or the built mod of a pack), and the launcher's binaries
     `rustcraft-launcher-linux-x86_64` and `rustcraft-launcher-windows-x86_64.exe`;
   - `server-image` runs `docker-image.yml`: `ghcr.io/<repo>/rustcraft-server:v0.27`, `:0.27` (which
     `v0.27.1` moves) and `:latest`. They are public at once, before the draft is published;
   - `attest-image` and `draft-release` sign where the image and the archives were built
     (provenance attestations);
   - `draft-release` computes `SHA256SUMS.txt` and drafts the GitHub release.
6. **Publish the draft** on GitHub (Releases), once you have played the archives. Anyone can check
   one: `gh attestation verify rustcraft-v0.27-linux-x86_64.tar.gz --repo <repo>`. Publishing it
   starts `launcher-index.yml`, which offers it in the launcher.
7. **Update the site and the wiki** if they say the version.

To give up a version not published yet: delete the draft, then the tag
(`git push --delete origin v0.27`), fix `main` and tag again. The tags of the image move with the new
run. A version published is not taken back: release the next patch.

## The nightly

Nothing to do by hand. `nightly.yml` starts at the end of each run of the CI on `main`, and at
03:17 UTC for a day without a push (GitHub starts a schedule hours late, or never: it is only the
fallback). Once a day (UTC), the first start that finds no nightly of that day:

1. takes the newest commit of `main` whose CI (`ci.yml`) is green, and stops there when it is the
   nightly already. `main` itself may be ahead: a commit still being tested, or red, waits;
2. names the version and writes the notes once (`cargo xtask version --nightly`, `cargo xtask
   notes`: the newest fragments of `changelog.d/`), for every job after it;
3. builds the archives (`archives.yml`) and the server image (`docker-image.yml`), without any right
   to write to the repository's contents;
4. publishes them (`tools/dev/nightly_release.py`): the pre-release and the tag `nightly`, never
   `latest`, and the image `:nightly`. The archives keep their names
   (`rustcraft-nightly-linux-x86_64.tar.gz`, `rustcraft-nightly-windows-x86_64.zip`), so a link to
   them always gives the last one.

The new nightly is uploaded to a draft, checked, and swapped with the old one, which stays as the
draft `nightly-previous`. A failure on the way leaves the old nightly, or puts it back; the next run
starts again. Between the two the links answer nothing for a second or two.

The nightly has no provenance attestation: GitHub signs the commit the workflow started from, the
head of `main`, which is often newer than the green commit that was built. Its page and the game say
the commit.

By hand:

- **publish one now**: `gh workflow run nightly.yml` (it still takes the newest green commit);
- **the archives of a branch**, to have them tested: `gh workflow run nightly.yml --ref <branch>`;
  they are artifacts of the run, kept 7 days, and nothing is published;
- **go back to the nightly before**: `gh workflow run nightly.yml -f rollback=true`. The next night
  publishes the newest green commit again: to stay back until a fix is on `main`, also run
  `gh workflow disable nightly.yml`, and `gh workflow enable nightly.yml` after it. Only one nightly
  is kept; rolling back twice comes back to the first;
- **stop the channel**: disable the workflow, then `gh release delete nightly --cleanup-tag`;
- **a nightly on this machine**: `RUSTCRAFT_VERSION=$(cargo xtask version --nightly) just play`.

The releases must not be made immutable in the settings of the repository: the nightly, the
launcher's builds (`nightly-builds`) and the browser's builds (`web-builds`) replace theirs.

## The launcher's index

The Rustcraft Launcher (`launcher/`) reads one file,
`https://github.com/<repo>/releases/download/nightly-builds/index.json`: the versions it can
install, newest first, each with its archives (URL, size, SHA-256), commit, network protocol,
world format and notes, and the launcher itself.

The pre-release `nightly-builds` (never `latest`) holds:

- each nightly under its own version, kept by `tools/dev/nightly_release.py` after it publishes it:
  `rustcraft-<version>-linux-x86_64.tar.gz`, `rustcraft-<version>-windows-x86_64.zip`,
  `rustcraft-<version>.json` (commit, build time, protocol, world format) and `notes-<version>.md`
  (the fragments). A nightly is removed 14 days after the newest one (`KEEP_DAYS`);
- the launcher of the last nightly, `rustcraft-launcher-linux-x86_64`,
  `rustcraft-launcher-windows-x86_64.exe` and `rustcraft-launcher.json` (its version);
- `notes-<version>.md` of each stable release, copied from its page;
- `index.json`.

`tools/dev/launcher_index.py` writes the index again whole from what GitHub holds: the nightlies
of `nightly-builds` whose JSON and both archives are there, and the published stable releases whose
two archives are there. The protocol and world format of a stable release are read from git at its
tag (null for a tag from before `crates/protocol/changes/`). The `index` job of `nightly.yml` runs it
after each nightly, and `launcher-index.yml` when a release is published by hand, or by hand
(`gh workflow run launcher-index.yml`). `--dry-run PATH` writes it locally and uploads nothing.

## The server image

`docker-image.yml` also publishes `:dev-<sha>` for each push of `main` that changes the server; its
server says the nightly of the day and its commit. The machine of the official server waits for that
run before it deploys a commit, and refuses one whose run was cancelled. So each push builds its image
to the end, beside the others: the workflow has no `concurrency` group, and keeps the name of its
file, which the script installed on the machine reads.

## Why not cargo-dist

Looked at on paper on 2026-12-10 (version 0.34), and not adopted. It would bring installers (a shell
and a PowerShell script, an `.msi`) beside the archives, checksums, attestations and notes we have.
Against that:

- an archive of the game is mostly not its binaries: `data/`, the packs of the network in
  `data/network/`, the mods built to WebAssembly. `dist` takes extra folders as they are
  (`include`), so a step of ours would still build the mods and lay the folders out: the part of
  `generate_release.py` that matters stays;
- it puts the binaries at the root of the archive, where the game has `bin/` beside `data/`, and its
  script installers are made for binaries on the `PATH`, not for a game and its data;
- it generates its own `release.yml`, driven by the tags of versions. The nightly (one release
  replaced each night, from the newest green commit) and the server image would stay ours beside it.

Worth another look when an installer for Windows is wanted, for its `.msi` alone.
