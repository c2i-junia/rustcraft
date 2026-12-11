# Contributing to Rustcraft

Issues and pull requests are welcome. To know where to help, look at the existing
[issues](https://github.com/rustcraft-dev/rustcraft/issues); to report a bug, a piece of feedback from
a game or an idea, open one with its form. A security vulnerability is not reported in an issue:
see [SECURITY.md](./SECURITY.md).

Everything in the repository is in English: code, comments, commits, the changelog.

- How to build and run the game: [docs/tutorials/first-build.md](./docs/tutorials/first-build.md).
- The whole documentation, for players and contributors: [docs/README.md](./docs/README.md).
- How the crates fit together, the order of a server tick and of a client frame, and what must
  stay true: [ARCHITECTURE.md](./ARCHITECTURE.md), the map, and
  [docs/reference/architecture/](./docs/reference/architecture/README.md), the details.
- The rules the coding agents follow, which also describe what a change rebuilds and how to write
  a test: [AGENTS.md](./AGENTS.md).

## Checks

Run `just check` before committing: it checks the formatting (`cargo fmt`), runs clippy without
any warning allowed, and runs the tests (`just test`). The CI runs the same three steps.

Before a push, `just prepush` checks in a minute or two what the CI refuses first:
`tools/dev/test-hygiene.sh` (no new golden screenshot, no literal count of content, no literal text
locator in the end-to-end tests; see "Writing tests" in [AGENTS.md](./AGENTS.md#writing-tests)),
the formatting, and clippy on what changed. `just install-hooks` makes git run it before each
push.

A change of the content alone (`assets/content/**/*.ron`) needs no build: `just check-content`
names the file, the key and the reason of the first error
([docs/reference/content-format.md](./docs/reference/content-format.md)).

Three more checks are local only, each with a tool to install (the recipe says how when it is
missing):

| Recipe | Tool | What it checks | Configuration |
|---|---|---|---|
| `just typos` | [typos](https://github.com/crate-ci/typos) | spelling, in the code and the docs | `typos.toml` |
| `just toml-fmt` | [taplo](https://taplo.tamasfe.dev/) | the formatting of the `Cargo.toml` files and of the tools' configurations | `taplo.toml` |
| `just deny` | [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) | the advisories, the licenses and the sources of the dependencies | `deny.toml` |

## Tests

- While working, run the tests of what you change: `cargo test -p <crate> --lib -- <filter>`.
- `just test-fast` runs the tests without the end-to-end ones of `client/src/e2e/`: about 10 s.
- `just test-smoke` runs the smoke tests, about 100 end-to-end tests that the CI runs at each
  push; all of them run each night.
- `just test` runs every test, the client's beside the other crates' rather than after them:
  about 4 minutes on 32 threads.

On Linux, the tests also draw the UI off screen and compare it with golden screenshots, which
only report, and end-to-end tests drive the whole client like a player. The levels at which the
tests run: [docs/how-to/run-the-tests.md](./docs/how-to/run-the-tests.md); how the end-to-end
tests work and how to write one:
[docs/how-to/write-an-e2e-test.md](./docs/how-to/write-an-e2e-test.md); the goldens:
[docs/how-to/update-goldens.md](./docs/how-to/update-goldens.md).

A test catches a bug; it does not describe today's game. Before adding one, read "Writing tests"
in [AGENTS.md](./AGENTS.md#writing-tests): no new golden, no literal count or list of content, no
literal English text as a locator.

## Commit messages

We follow the [Conventional Commits specification](https://www.conventionalcommits.org/en/v1.0.0/).
Our commit types are inspired by the
[Karma specification](http://karma-runner.github.io/6.4/dev/git-commit-msg.html).

```
<type>[optional scope]: <description>

[optional body]

[optional footer(s)]
```

Allowed `<type>` values:

- **feat** for a new feature for the user, not a new feature for a build script. Such a commit
  will trigger a release bumping a MINOR version.
- **fix** for a bug fix for the user, not a fix to a build script. Such a commit will trigger a
  release bumping a PATCH version.
- **perf** for performance improvements. Such a commit will trigger a release bumping a PATCH
  version.
- **docs** for changes to the documentation.
- **style** for formatting changes, missing semicolons, etc.
- **refactor** for refactoring production code, e.g. renaming a variable.
- **test** for adding missing tests, refactoring tests; no production code change.
- **build** for updating build configuration, development tools or other changes irrelevant to
  the user.

Write commit messages in the present tense ("add feature X" instead of "added feature X").

## Changelog and protocol

A change players or operators can see adds one file to [`changelog.d/`](./changelog.d/README.md):
a short header (`kind`, `area`) and the text for the players. `just xtask changelog` checks the
fragments and prints what the next version would say. [`CHANGELOG.md`](./CHANGELOG.md) and the
pages of [`docs/releases/`](./docs/releases/README.md) are generated by `cargo xtask release
<version>`, which assembles the fragments, sets the version of the crates and removes the
fragments; it creates no commit, no tag and no pull request.

A change of the network protocol adds one file to
[`crates/protocol/changes/`](./crates/protocol/changes/README.md). The build counts those files
into the protocol number and hashes their names: a game and a server built from different changes
refuse each other as another version. No number is written by hand;
[docs/reference/protocol.md](./docs/reference/protocol.md) lists the changes.

## Branches

- Use the naming convention `<type>/<name>` for branches introducing new features. Only use
  lowercase letters, numbers, and dashes.
- The `main` branch should always compile successfully and be free of warnings. Use `cargo check`.
- Experimental branches are allowed to include code that does not build successfully.
- Prefer rebasing over merging.

## Dependencies

The versions of the root workspace's dependencies are written once, in `[workspace.dependencies]`
of the root `Cargo.toml`; a crate takes one with `workspace = true` and adds the features it
needs. A change of `Cargo.lock` or of a feature rebuilds Bevy and every dependency: keep it apart
from other changes. `hub/`, the mods of the packs, `crates/modapi`, `crates/minigame-kit` and
`crates/habitants` are workspaces of their own, with their own versions.
