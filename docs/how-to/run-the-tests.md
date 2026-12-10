# Run the tests

`just check` and `just test` run every test; `just test-fast` leaves the end-to-end ones out, and
`just test-smoke` runs only their smoke tests ("Levels", below). See "Checks" in
[CONTRIBUTING.md](../../CONTRIBUTING.md#checks).

| Command | What it runs | About |
|---|---|---|
| `cargo test -p <crate> --lib -- <filter>` | the tests of what you changed | seconds |
| `cargo test -p server --test it <file>::` | the integration tests of one file of `server/tests/` | a minute |
| `just test-fast` | every test but the end-to-end ones of `client/src/e2e/` | 10 s once built |
| `just test-smoke` | the smoke tests, about 100 end-to-end tests (cargo-nextest) | minutes |
| `just test` | every test | 4 min on 32 threads |
| `just check` | fmt, clippy and `just test` | |

`cargo test -p server --lib <filter>`, without `--lib`, builds every integration test of the
server too: always pass `--lib` for the unit tests. Writing a test: [Write an end-to-end test](./write-an-e2e-test.md),
and "Writing tests" in [AGENTS.md](../../AGENTS.md#writing-tests).

## Levels

The tests run at three levels: what costs the most runs less often, never not at all.

| When | What | Where | About |
|---|---|---|---|
| Before a commit, locally | The tests of what changed (`cargo test -p <crate> --lib -- <filter>`), `just test-fast` (everything but the end-to-end tests) when in doubt | your machine | 2 min |
| Each push to `main` and each pull request (blocking) | fmt, clippy, every test of `shared`, the Codex and the server (unit and integration), every test of the client but the end-to-end ones (goldens included, which only report: [Update the goldens](./update-goldens.md)), and the **smoke tests**: about 100 end-to-end tests | `.github/workflows/ci.yml`, jobs side by side | 15 min |
| Each night (02:00 UTC), or by hand | **every** end-to-end test, in 4 slices; a failure opens an issue (or comments the one open) instead of holding back the pushes | `.github/workflows/nightly-e2e.yml` | 15 min |

- **Smoke tests**: the profile `smoke` of `.config/nextest.toml` lists them, by full name: at least one per screen and per mode of the game (menus, singleplayer, multiplayer, accounts, the hub and its network, mini-games, settings, pause, inventory, chat, survival, portals, widgets...), the shortest and widest of each. `just test-smoke` runs them locally (cargo-nextest). A new screen or mode gets one there; a new end-to-end test of an existing screen goes in the nightly run only, which needs nothing.
- **cargo-nextest** runs the end-to-end tests in the CI, each in its own process, an end-to-end test taking two places (at most half the cores draw at once, as in one process). `cargo nextest run -p client --lib --profile smoke --partition count:1/2` runs one slice as the CI does.
- **The server's machine** deploys a commit of `main` once the jobs of what it runs passed (`fmt`, `clippy`, `shared-server`): a red client never holds it back. Renaming one of these jobs or steps means renaming it in `CI_STEPS` of `deploy/systemd/rustcraft-autoupdate.sh`.

## A loaded machine

The suites run beside each other and beside builds, so a test must pass however slow the machine is, and fail only on a bug. A deadline is there to turn a hang into a failure, never to time the game: it is far above what a loaded machine takes (`SERVER`; 60 s in the server's tests), and a test that passes never waits for it. What the game does in time is counted in ticks or frames, not in seconds of the machine. A test that looks at the client while the server's clock runs (a shot of the camera, a countdown) holds that clock (`server::ServerClock`, through `ServerOptions::clock`) and lets it through a tick at a time until the client shows what is looked at (`step_until` in `client/src/e2e/staging.rs`). A server held this way goes on sending: a server whose time stood would send nothing, and its clients would drop it after 15 s. The threads that make the chunks of a solo server give way to every other at the normal priority, which on a loaded machine left them without a turn for minutes: a test that starts a solo server first calls `server::testing::generation_at_full_priority()` (the e2e harness does).

## Main stays green

A CI that is always red no longer tells anything. A test red on `main` that is not fixed within the hour goes into quarantine: `#[ignore = "flaky/broken: #NNN"]`, with an issue (label `bug`) holding the failure of the CI, and is enabled again by the commit that fixes it. In the CI, nextest (profile `ci`, and `smoke`) runs a failing test once more and reports it FLAKY when it then passes, instead of failing the run; the seas of clouds and the portal seams get two more tries. A FLAKY in a run is still a bug to look at.

Most reds were not bugs but tests that froze a detail of the content (a count of items, the text of a button, a golden screenshot): how to write a test that does not is in "Writing tests" of [AGENTS.md](../../AGENTS.md#writing-tests). `tools/dev/test-hygiene.sh` refuses a diff that adds such a test; `just prepush` and the CI's job `test-hygiene` run it.
