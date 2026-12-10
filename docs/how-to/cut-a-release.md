# Cut a release

Rustcraft has two channels today, and a third planned:

| Channel | Version | Built | Who plays it |
|---|---|---|---|
| **Stable** | `0.27.0` (tag `v0.27`) | by hand, from a tag | everyone: the archives, the AUR, the server image `latest` |
| **Nightly** | `0.27.0-nightly.20261210` | each night `main` changed | testers, the official test server |
| Preview | `0.27.0-rc.1` | later, from a frozen `release/0.27` branch | once the official server has steady traffic |

A nightly is named after the release it leads to: the version of the crates with its minor
number raised, and the day it was built. It sorts after the stable release before it and before
the stable release it leads to (`0.26.0 < 0.27.0-nightly.20261210 < 0.27.0`).

## Where the version lives

- The version of the game is the `version` of `client/Cargo.toml`, `server/Cargo.toml` and
  `shared/Cargo.toml`, which must agree: `release.yml` compares each to the tag. It is not in
  `[workspace.package]`.
- `cargo xtask version` prints it (`0.26.0`); `cargo xtask version --nightly` prints the
  nightly of today, in UTC (`0.27.0-nightly.20261210`); `--date YYYYMMDD` names another day.
- The game's build script (`crates/game/build.rs`, logic in `crates/game/src/version.rs`)
  names the build from three environment variables of the build:
  - `RUSTCRAFT_VERSION`: the version in full, as `cargo xtask version` prints it. It wins over
    the rest; a nightly version makes the channel `nightly`.
  - `RUSTCRAFT_CHANNEL`: `dev`, `nightly` or `stable`. Without it, a debug build is `dev` and
    any other (`play`, `release`) is `stable`, named after the crates.
  - `RUSTCRAFT_NIGHTLY_DATE`: the day of a nightly built with `RUSTCRAFT_CHANNEL=nightly`
    alone; today in UTC without it. Prefer `RUSTCRAFT_VERSION` in the CI, so that every job of
    one nightly names it alike, even across midnight.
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
   `docs/releases/README.md` and `docs/reference/protocol.md`, sets the version of the three
   crates in their `Cargo.toml` and in `Cargo.lock`, and removes the fragments it used. It
   creates no commit, no tag and no pull request.
3. **Review and commit.** Read the diff, mainly the new page: it is what players read in the
   game and on the GitHub release. Commit it alone:

   ```sh
   git commit -am "release: 0.27.0"
   ```

   Push it to `main` as any other commit.
4. **Tag.** A version whose patch is 0 is tagged with two numbers, as the page is named:

   ```sh
   git tag v0.27 && git push origin v0.27
   ```

5. **What `release.yml` does with the tag** (`.github/workflows/release.yml`):
   - `check-version` refuses a tag that is not the version of the three crates, or that has no
     page in `docs/releases/`;
   - `archives` runs `dev-build.yml` with the version: `rustcraft-v0.27-linux-x86_64.tar.gz` and
     `rustcraft-v0.27-windows-x86_64.zip` (`tools/dev/generate_release.py`);
   - `server-image` runs `docker-image.yml`: `ghcr.io/<repo>/rustcraft-server:v0.27`, and
     `latest` for a final version;
   - `draft-release` checks the content of the archives, writes the notes from the version's
     page, computes `SHA256SUMS.txt` and drafts the GitHub release with the archives.
6. **Publish the draft** on GitHub (Releases), once you have played the archives.
7. **Update the AUR packages** (below), then the site and the wiki if they say the version.

## The AUR

Two packages live in `deploy/aur/`: `rustcraft-bin` (the Linux archive of the release) and
`rustcraft` (built from the tag's sources). Once the release is published:

```sh
gh release download v0.27 --pattern SHA256SUMS.txt --dir /tmp/rc-0.27
curl -L -o /tmp/rc-0.27/v0.27.tar.gz https://github.com/<repo>/archive/v0.27.tar.gz
cargo xtask aur 0.27 --sums /tmp/rc-0.27/SHA256SUMS.txt --source /tmp/rc-0.27/v0.27.tar.gz
```

`cargo xtask aur` sets `pkgver` (`0.27.0`), `_tag` (`v0.27`, which names the archive and the
sources), `pkgrel` (1, or `--pkgrel N` to rebuild the same version) and the `sha256sums` of each
`PKGBUILD`, and writes each `.SRCINFO` without `makepkg`. A sum not given is `SKIP`, and it says
so. It reads the assignments of the PKGBUILDs itself and refuses what it cannot read (a command
substitution, an unknown variable), so keep them plain. It publishes nothing: commit the diff,
then push each folder to its AUR repository (`ssh://aur@aur.archlinux.org/<package>.git`), by
hand for now.

The `rustcraft` package builds the layout of the sources since the move to `assets/` and
`games/`: it works for the tags made after it, not for `v0.26` and older.

## A nightly

Nothing to do by hand: a nightly is a build of `main`. Today `dev-build.yml` builds the archives
of `main` each night it changed (as workflow artifacts named `dev-<sha>`, kept 7 days) without
naming them by channel: the game in them says the version of the crates, as a stable build.
To build one by hand, as the CI will:

```sh
RUSTCRAFT_VERSION=$(cargo xtask version --nightly) just play
```

## What the CI should do next

None of this is done: the workflows are left as they are until it is decided. In order:

1. **A public nightly with its name** (`.github/workflows/dev-build.yml`):
   - in the `changes` job, compute the name once and hand it to the build jobs:
     `echo "version=$(cargo run -q -p xtask -- version --nightly)" >> "$GITHUB_OUTPUT"` (the
     xtask has no dependency: a few seconds);
   - in `build-linux` and `build-windows`, set `RUSTCRAFT_VERSION` to it in the `env` of the
     step that runs `generate_release.py`, and pass the version as the archive's name
     (`generate_release.py v0.27.0-nightly.20261210`) instead of `dev-<sha>`;
   - a new job `publish-nightly` (after both builds, on `schedule` and `workflow_dispatch` only,
     `permissions: contents: write`) that moves the tag `nightly` to `GITHUB_SHA`
     (`git tag -f nightly && git push -f origin nightly`) and replaces the assets of a GitHub
     release `nightly` marked pre-release (`gh release create nightly --prerelease --title
     "Nightly 0.27.0-nightly.20261210"` the first time, `gh release upload nightly --clobber`
     after), with a `SHA256SUMS.txt` and notes from `cargo xtask changelog`. Its title names
     the version; the asset names stay stable (`rustcraft-nightly-linux-x86_64.tar.gz`) so that
     a link to the latest nightly never changes.
   - keep `retention-days: 7` for the workflow artifacts of a manual run.
2. **The server image `:nightly` and `:x.y`** (`.github/workflows/docker-image.yml`, step "Name
   the image tags"):
   - a push to `main` adds `${image}:nightly` beside `dev-<sha>`, and the build passes
     `--build-arg RUSTCRAFT_VERSION=$(cargo xtask version --nightly)`; `deploy/docker/Dockerfile`
     then needs `ARG RUSTCRAFT_VERSION` and `ENV RUSTCRAFT_VERSION=...` in its build stage, and
     the server reads it (`server/src/main.rs` reads `RUSTCRAFT_COMMIT` alike; today the server
     tells `CARGO_PKG_VERSION`);
   - a release `vX.Y` or `vX.Y.Z` also tags `${image}:X.Y` (the line of the version: `v0.27.1`
     moves `:0.27`), beside `:vX.Y` and `latest`.
   - the official test server follows `:nightly` (its auto-update timer already deploys `main`).
3. **A job for the AUR** (`.github/workflows/release.yml`, a job `aur` after the release is
   published, so on `release: types: [published]` in a workflow of its own, `aur.yml`):
   download `SHA256SUMS.txt` and the tag's archive, run `cargo xtask aur <version> --sums ...
   --source ...`, then push `deploy/aur/rustcraft-bin` and `deploy/aur/rustcraft` to the AUR
   with an SSH key in a secret (`AUR_SSH_KEY`), e.g. with `KSXGitHub/github-actions-deploy-aur`
   or plain `git push` to `aur@aur.archlinux.org`; and open a pull request with the updated
   `deploy/aur/` to keep the repository in step.
4. **Artifact attestations**: in `release.yml`'s `draft-release` (and in `publish-nightly`), add
   `permissions: id-token: write, attestations: write` and a step
   `actions/attest-build-provenance@v2` with `subject-path: dist/rustcraft-*` (and the
   `SHA256SUMS.txt`); for the server image, `subject-name: ghcr.io/<repo>/rustcraft-server` and
   the digest from `docker push` with `push-to-registry: true`. Players then check an archive
   with `gh attestation verify <file> --repo <repo>`.
5. **Try `cargo-dist`** on a branch, not on `main`: `dist init` writes `dist-workspace.toml`
   and its own `release.yml`, which would replace ours. Compare what it gives (archives,
   Windows installer, install script, checksums) with `generate_release.py`, which also lays
   out `data/` and `data/network/` and builds the mods: `dist` needs that as
   `include`/`build-command` hooks. Keep our workflow until the comparison says otherwise; no
   `dist` configuration is in the repository yet, on purpose.
