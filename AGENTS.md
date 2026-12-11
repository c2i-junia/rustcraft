# Notes for coding agents

Everything in the repository is in English: code, comments, commits, the changelog.

This file is the one source of the rules for every agent (Claude Code, Codex, Gemini CLI...):
`CLAUDE.md` and `GEMINI.md` only import it. Edit this one.

When rules differ, an `AGENTS.md` (or the file of your agent, such as `CLAUDE.md`) above the
checkout wins over this file, and this file wins over `README.md` and `CONTRIBUTING.md`. The one
above holds the rules of the checkout's owner for their own machine. An agent that does not load
files above the root of the repository reads it before anything else, if it exists: `../AGENTS.md`
(beside the checkout and its worktrees).

## Where things are

- The root cargo workspace: `shared` (the game's logic and worldgen), `server`, `client` (Bevy, a
  library that does not depend on `server`), `crates/game` (the game's binary, `client`, which
  hands the client the server it embeds for Singleplayer), `crates/codex` (the Codex and the
  texts it reads), `crates/protocol`, `crates/rc_core` (the base under `shared`, with no game in
  it), `crates/rc_modhost` (the bindings of the mods' API that the server implements),
  `crates/rc_audio` (the sound engine) and `crates/rc_perf` (the performance report). Run the
  game with `cargo run -p rustcraft-game`.
- Workspaces of their own, outside the root one: `hub/`, `launcher/` (the Rustcraft Launcher,
  egui; `launcher/README.md`), `crates/modapi`, `crates/minigame-kit`
  and the mods of the packs (`assets/content/*/mod`, `games/*/mod`).
- Assets are in `assets/`, the packs of the official network in `games/` (a release puts them
  in `data/` and `data/network/` beside `bin/`), the generators of the assets in
  `tools/assetgen/` (a uv project: `just assetgen list`, `run <target>`, `check`; what each one
  writes is in `tools/assetgen/assetgen/manifest.toml`, see `docs/how-to/add-a-block.md`), the
  development scripts in `tools/dev/`, recipes in `Justfile`, and the
  map of the architecture in `ARCHITECTURE.md` (details in `docs/reference/architecture/`).
  Never `find /`.
- UI goldens: `client/tests/golden/`. `UPDATE_GOLDEN=1` rewrites the ones a test run touches.
  Running the tests: `docs/how-to/run-the-tests.md`; writing an end-to-end test and updating a
  golden: `docs/how-to/write-an-e2e-test.md`, `docs/how-to/update-goldens.md`.
- Benchmarks: `client/src/world/rendering/bench.rs`, `client/src/e2e/bench.rs` and
  `server/src/world/bench.rs`, run in release with `--ignored`. The rim bench (A/B of client
  binaries): `just bench-build PATH`, then `just bench-rim`; see `tools/bench-rim/run.sh`.
- Performance reports: `<game folder>/perf-reports/<date>.txt` (`crates/rc_perf/`, fed by
  `client/src/perf_report/`), drawn by `just perf-viewer`. A report given to you says how to read
  it. Time a span of code for it with `shared::perf_scope!("client.name")`.
- Telemetry (Video → "Send performance data"): the game sends each minute of a stay in a world
  to the hub (`client/src/perf_report/telemetry/`, types in `crates/protocol/src/telemetry.rs`,
  the hub's side in `hub/src/telemetry/`); servers with a realm send theirs
  (`server/src/perf/telemetry.rs`). The nightly digest for an agent: `just telemetry-digest`.

## Git

- When nothing says where to push, push straight to `main`: no branch of your own, no pull
  request.
- Commit messages follow Conventional Commits; the types are in `CONTRIBUTING.md`.
- Never put yourself as a co-author of a commit: no `Co-Authored-By` line, no line naming
  the agent or its session. Keep the git identity already configured.
- A change players or operators can see adds a file to `changelog.d/` (`<date>-<slug>.md`: a
  header with `kind` and `area`, then the text for the players; format in `changelog.d/README.md`).
  `just xtask changelog` checks the fragments and shows the next version. Never edit
  `CHANGELOG.md` or `docs/releases/`: `cargo xtask release <version>` generates them.
- A change of the network protocol adds a file to `crates/protocol/changes/` (a short kebab-case
  name, one paragraph that says what changed; its `README.md`). Never write a number: the build
  counts the files into `PROTOCOL_ID` and hashes their names into `PROTOCOL_HASH`, which is what
  a client and a server compare, so two branches never conflict and never take each other for
  the same version. `docs/reference/protocol.md` is generated from the folder at each release
  (`just xtask protocol`): leave it out of a feature branch.
- `docs/reference/cli.md`, `commands.md` and `modapi.md` are generated from the code: after a
  change of the command-line options, of the chat commands or of the WIT, run `just docs` and
  commit the pages with the change (a test of the server fails while `commands.md` differs).

## Builds

What a change rebuilds:

- `assets/content/**/*.ron` (blocks, items, recipes, mobs, tags...): nothing. See Content.
- `assets/lang/*.ron` and `assets/codex/guides/*.md`: nothing. The client and `crates/codex` read
  them at run time.
- The client's shaders (`client/src/**/*.wgsl`) and `assets/ui/theme.ron`: nothing in a `dev` or
  `play` build, which reads them from the sources at start-up and reloads them when saved
  (`client/src/shader_assets.rs`, `client/src/ui/theme.rs`); a release, a page and Android embed
  them.
- A crate of ours: itself and the crates that depend on it. `shared`, `crates/rc_core` or
  `crates/protocol` rebuilds `server`, `codex` and `client`; `server` and `client` rebuild
  themselves and relink the game's binary (`crates/game`), not each other.
- The dependencies (Bevy and the rest) are built once per `target/` and per profile, and never
  again unless `Cargo.lock`, the features, the rustflags or the toolchain change.

So, to rebuild as little as possible:

- While iterating, `cargo check -p <crate>` on the crate you edit, not the workspace: 3 to 4
  times cheaper than a build (about 4 s after an edit of the client, 2 s after one of the
  server).
- Do not build before testing out of habit: `cargo test` compiles a crate again with its tests
  (`cfg(test)`) and reuses nothing of `cargo build` for that crate (the client's tests are a
  second compile of the client). Run the tests you need straight away.
- Group the edits of `shared`, `crates/rc_core` and `crates/protocol`: each one rebuilds `server`,
  `codex` and `client`.
- Commit when it suits you: only the game's binary embeds the commit (`crates/game/build.rs`),
  never `client` or `server`. A dev build embeds `dev` and reads nothing of git, so a commit, a
  `git add` or a checkout rebuilds nothing; a `play` or release build relinks the binary after a
  commit or a checkout, and `git status` or `git add` rebuild nothing there either.
- Leave `.cargo/config.toml` and the profiles of `Cargo.toml` alone, and do not change features
  or rustflags along the way: Cranelift for our crates, LLVM for the dependencies, mold, and
  features unified over the workspace so that `-p client`, `-p server` and the tests share one
  build of Bevy.
- Never `cargo clean`: it throws the dependencies away.
- Build, test, check and lint through `cargo gc` when cargo-gc is installed (`cargo gc test -p
  server --lib <filter>`, `cargo gc clippy ...`), as the `Justfile` and the scripts do through
  `tools/dev/cargo.sh`: after each command it removes from `target/` the builds no recent command
  used, which plain Cargo keeps for good. `cargo run` stays plain. A `target/` that grew before
  it: `touch shared/src/lib.rs crates/protocol/src/lib.rs` (a build that compiles nothing marks
  no incremental cache as used), build through it each profile you use, then `cargo gc
  --unused`.
- `cargo clippy` does not reuse `cargo build` (about 30 s): run it at the end of a lot.

Worktrees:

- Each worktree has its own `target/`; never share one through `CARGO_TARGET_DIR`. Reuse a
  worktree that is free rather than making a new one: its `target/` is already built.
- Claude Code's WorktreeCreate hook (`.claude/hooks/worktree-create.sh`) fills the `target/` of
  a new worktree with the main checkout's built dependencies; a bare `git worktree add`, or an
  agent that does not run the hook, builds them from scratch. By hand: `echo '{"name":"<name>","cwd":"<path of the main checkout>"}' |
  .claude/hooks/worktree-create.sh`.
- Keep worktrees beside the main checkout, never inside it: cargo merges the
  `.cargo/config.toml` of every parent directory, which makes every built crate stale.
- An agent that only reads, searches or reviews needs no worktree and no build.

## Tests

- While iterating, run the targeted tests of what you change (`cargo test -p <crate> <filter>`).
  Run `just test-fast` before a commit, and `just check` (fmt, clippy, the whole suite) once per
  lot, after the last edit. Do not rerun a check without a code change in between.
- Filters that build only what they need: `cargo test -p server --lib <filter>` (without `--lib`,
  the integration tests are built too); `cargo test -p server --test it <file>::` for those of
  one file of `server/tests/`, which are modules of one binary (`server/tests/it.rs`; a new file
  needs its `mod` there; all of them: `tools/dev/test-server-it.sh`);
  `cargo test -p client --lib -- <filter>` for the client's unit and end-to-end tests;
  `cargo test -p shared --lib <filter>`.
- Goldens only report: by default (`GOLDEN` unset) a golden that differs writes its `.actual.png`
  and `.diff.png` and warns, without failing; `GOLDEN=strict` fails on it, `UPDATE_GOLDEN=1`
  rewrites it. Add none ("Writing tests"); see `docs/how-to/update-goldens.md`.
- `just prepush` checks what the CI refuses first in a minute or two: the tests the diff adds
  (`tools/dev/test-hygiene.sh`, see "Writing tests"), the formatting of the root and of `hub/`, and
  clippy on what changed since `origin/main`. `just install-hooks` runs it before each push.
- `just check` remembers the tree that last passed and returns at once on it (`--force` skips
  the memo). The suites of `just check` and `just test-fast` run under a lock shared by all
  worktrees: a second run waits for the first.
- Run long commands in the background and wait for their completion notification. Never write
  `sleep`, `until` or `pgrep -f` loops to wait: a `pgrep -f` loop matches itself.

## Writing tests

A test exists to catch a bug, not to describe today's game. The game changes every day: items,
mobs, texts, keys, buttons, colours and numbers come and go. A test that fails when one of them
changes, with no bug, is a broken test: it turns the CI red for everyone and teaches them to
ignore it.

Before writing a test, answer two questions:

1. What bug does it catch? Say it in the test's name (`a_walk_is_predicted_without_a_correction`,
   not `test_walk`).
2. Would it fail tomorrow if someone added an item, a mob, a text, a key, a button or a screen,
   or retuned a number, without any bug? If so, rewrite it before committing.

Write tests of behaviour:

- What a player can do, what the server accepts or refuses, what is saved and loaded back, what
  stays true for every element of the content (every mob has a spawn egg, no two default keys
  clash, every text of every language is drawn by the font).
- Read from the data what you check against: walk the registry, the catalog, the lang files, the
  migrations. Assert properties (present, unique, sorted, within bounds), not a list or a count
  copied from today's content.
- Compare relations, not tuned values: sprinting is faster than walking, a fall of 30 blocks
  kills, the stairs go down. Never `assert_eq!` a speed, a damage, a position or a duration that
  someone will tune.
- In end-to-end tests, find an element by its role, `Name`, marker or lang key (`L::role`,
  `L::name`, `L::marker`, `L::lang`), never by a literal English text.
- Check the UI by its structure: the element exists, is visible, lies inside the window, does
  not overlap its neighbours (`h.assert_layout_sane()`).
- Test at the lowest level that catches the bug: a unit test for logic, a server test for rules.
  A new screen or mode gets one smoke end-to-end test; its details do not get one each.

Never:

- a new golden screenshot, a pixel comparison, or an assertion on a colour, a size, a position on
  screen or a font. To look at the UI, take review snapshots (`UI_SNAPSHOTS=1`, `h.snapshot`) and
  look at them yourself; the existing goldens only report (`GOLDEN`), they do not fail the CI;
- a literal count or list of content (`assert_eq!(items.len(), 24)`, "the last egg is the
  Tidecaller's", the tables of the hub written out one by one, the number given to a mob);
- an exact text a player reads ("[G] Respawn", the words of a toast);
- a test that passes with a known defect: write the intended behaviour and mark it
  `#[ignore = "defect: ..."]`;
- a sleep or a time measured on the machine: count ticks and frames
  (`docs/how-to/run-the-tests.md`).

When your change turns someone else's test red:

- If it caught a real bug, fix your code.
- If it froze a detail you changed, do not update the expected value: rewrite the test so that
  it reads the data or checks a property, in the same commit. "test: follow …" or "update golden
  after rebasing" means a test that should have been rewritten.

`just prepush` runs `tools/dev/test-hygiene.sh`, which refuses a diff that adds a golden, a
screenshot assertion, a literal count of ten or more, or a literal text locator in `e2e/`.
A line ending in `// hygiene: <reason>` passes; give a reason that a reviewer would accept.

## Content

Blocks, items, recipes, smelting, fuel, tags, families, aliases and mobs are data, in
`assets/content/rustcraft/*.ron`: adding or tuning one is an edit there, with no Rust and no build.
Then run `just check-content` instead of building: it names the file, the key and the reason of
the first error (about 0.5 s once the server is built; it builds the server, never the client).
In a running game or server, `/reload` reads them again. Schema and examples:
`docs/reference/content-format.md`.

For the texture of a new block or item, take it from the Pixel Perfection pack and draw one only
when the pack has none: `docs/how-to/add-a-block.md`.

## Mods

A pack is a folder of `assets/content/` beside `rustcraft/` (the Abyss: `assets/content/abyss/`),
or of `games/` for a game of the official network, with its mods' sources in `mod/`.
`just build-mods [--dev] [pack...]` builds them to `<pack>/*.wasm` (ignored by git, never
committed), in `target/mods/`, for `wasm32-wasip2`, never
in `dev`; packs named build those only (`just build-mods lobby skyblock`). Run it before the
server's tests that load mods (`server/tests/mods_*.rs`, `*_pack.rs`) and the end-to-end tests
of a pack; `just test` and `just check` do it themselves. Such a test checks its packs first
(`server::mods::testing::assert_built`) and fails with `Mod <pack>: <file> <cause>: run just
build-mods <pack>` when a `.wasm` is missing, older than its sources (its `mod/`,
`crates/modapi`, `crates/minigame-kit`) or built for another mod API: run that command, do not
look elsewhere. A test helper that loads a pack calls it. `just mod-dev <pack>` rebuilds a pack
at each save. How to write a mod: `docs/MODS.md`.

While iterating on the Abyss's native tests, build them with `--profile mod-test`, not the
`--release` of `tools/dev/check.sh`: about 8 s to rebuild after an edit, against 40 to 65 s with
the release's LTO (`docs/MODS.md`, Native tests).

## Running the game

- Agents run the game headless only, never on the desktop, through `tools/dev/headless.sh SECONDS
  <command>`: headless gamescope, silent, killed with everything it started after SECONDS (exit
  124). Never a bare `timeout` around gamescope: it leaves the game running.
- `just play [client args]` plays at release speed with fast rebuilds (the `play` profile).
- In-game pictures (`e2e::places`): run them in `--release`, about 25 s a stand against 60 to
  85 s in debug. The mods' wasm is read at startup, so while only a mod or the data change the
  built test binary stays valid. Take again only the stands that a change shows.
- Measure the GPU (benches, A/B runs) only when it is idle: first make sure no other client is
  running (the owner's `just play`). A busy GPU makes the numbers worthless.
- `just brp [SECONDS]` (in the background) runs the client headless with the Bevy Remote
  Protocol, to read the UI, send clicks and keys, and take screenshots: `docs/how-to/brp.md`.
- `just hot` (hot patching, `docs/how-to/hot-reload.md`) is for a person at the desktop; agents
  run it only as `tools/dev/headless.sh 240 just hot --interactive=false`.
