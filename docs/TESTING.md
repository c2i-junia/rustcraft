# Testing the UI

`just check` and `just test` run these tests with the rest of the suite; `just test-fast` leaves the end-to-end ones out, and `just test-smoke` runs only their smoke tests (see "Levels"). See "Checks" in the [README](../README.md#contributing).

## Levels

The tests run at three levels: what costs the most runs less often, never not at all.

| When | What | Where | About |
|---|---|---|---|
| Before a commit, locally | The tests of what changed (`cargo test -p <crate> --lib -- <filter>`), `just test-fast` (everything but the end-to-end tests) when in doubt | your machine | 2 min |
| Each push to `main` and each pull request (blocking) | fmt, clippy, every test of `shared`, the Codex and the server (unit and integration), every test of the client but the end-to-end ones (goldens included), and the **smoke tests**: about 100 end-to-end tests | `.github/workflows/ci.yml`, jobs side by side | 15 min |
| Each night (02:00 UTC), or by hand | **every** end-to-end test, in 4 slices; a failure opens an issue (or comments the one open) instead of holding back the pushes | `.github/workflows/nightly-e2e.yml` | 15 min |

- **Smoke tests**: the profile `smoke` of `.config/nextest.toml` lists them, by full name: at least one per screen and per mode of the game (menus, singleplayer, multiplayer, accounts, the hub and its network, mini-games, settings, pause, inventory, chat, survival, portals, widgets...), the shortest and widest of each. `just test-smoke` runs them locally (cargo-nextest). A new screen or mode gets one there; a new end-to-end test of an existing screen goes in the nightly run only, which needs nothing.
- **cargo-nextest** runs the end-to-end tests in the CI, each in its own process, an end-to-end test taking two places (at most half the cores draw at once, as in one process). `cargo nextest run -p client --lib --profile smoke --partition count:1/2` runs one slice as the CI does.
- **The server's machine** deploys a commit of `main` once the jobs of what it runs passed (`fmt`, `clippy`, `shared-server`): a red client never holds it back. Renaming one of these jobs or steps means renaming it in `CI_STEPS` of `hub/deploy/rustcraft-autoupdate.sh`.

### Main stays green

A CI that is always red no longer tells anything. A test red on `main` that is not fixed within the hour goes into quarantine: `#[ignore = "flaky/broken: #NNN"]`, with an issue (label `bug`) holding the failure of the CI, and is enabled again by the commit that fixes it. In the CI, nextest (profile `ci`, and `smoke`) runs a failing test once more and reports it FLAKY when it then passes, instead of failing the run; the seas of clouds and the portal seams get two more tries. A FLAKY in a run is still a bug to look at.

## UI screenshots
On Linux, the tests also draw the UI off screen and compare it with the golden screenshots of `client/tests/golden/`. They draw with lavapipe, the software renderer of Mesa (`vulkan-swrast` on Arch, `mesa-vulkan-drivers` on Ubuntu/Debian and Fedora), so that every machine draws the same pixels.

- A test without a golden writes it and fails: look at the image, then commit it.
- After a deliberate change of the UI, rewrite the goldens of the tests that show it, and only those: `UPDATE_GOLDEN=1 cargo test -p client --lib -- --exact <full name of the test>` (one `--exact` name per test, as `ui::hud::inventory::goldens::the_inventory_crafts_in_a_2x2_grid`). A wide filter such as `golden` rewrites every golden that differs, those of other changes in progress included. Look at each image rewritten before committing it.
- The end-to-end clients show a plain colour instead of the panorama of the main menu (`PlainPanorama`), so that the goldens of the menus do not change with its pictures. Only `menu_main` shows the real one (`Options::real_panorama`): it is the golden to rewrite when the panorama changes.
- The goldens of the inventory and of the item browser list a fixed few items in the catalog (`CatalogItems::for_pictures`, `24 / 24`), not the whole content, so that adding an item rewrites none of them. Only `item_browser_whole_content_1280x720` lists every item (its count, the first rows of the grid); rewrite it alone, when you decide to: `UPDATE_GOLDEN=1 cargo test -p client --lib -- --exact ui::hud::item_browser::goldens::the_whole_content_in_the_catalog_at_1280x720`. An item or a texture more can still move an icon of the item atlas: after adding one, `cargo test -p client --lib -- golden` (about a minute) says whether a golden moved.
- A test that fails writes `<name>.actual.png` and `<name>.diff.png`, with the differing pixels in red, next to the golden. The CI uploads them as the `golden-failures-*` artifacts (one per job of the client's tests).

## End-to-end UI tests
The tests in `client/src/e2e/` run the whole client headless, with the same wiring as the game (`app::add_client`), and drive it like a player: they find elements on screen, click, type, and read what is drawn. They need no window, but, like the golden screenshots, they draw with lavapipe (see above) and are ignored on other systems than Linux. Each `Harness` has its own temporary game folder and no fixed network port, so tests run in parallel, at most half the cores' worth of them running clients at once (more only take the cores from one another); in game, they go through the real integrated server.

- **Locators** (`Locator`, imported as `L`) describe what a player sees: `L::text("Singleplayer")` first, as text is what the player reads. For elements without text, use `L::name("ChatRoot")` (the `Name` of the element) or `L::marker::<Hotbar>()` (a component); a widget is found by the accessibility role and label every new widget carries, `L::role(Role::Button, "Play")`. `L::row("My world")` is the row of a text, and `locator.within(scope)` restricts a locator to the descendants of another. Hidden elements are never found, and a text made of spans is matched on its whole content. `L::text` and `L::text_containing` match displayed texts only, never the value of a text field: read a field with `h.value_of::<Marker>()`.
- **Real input**: `click` and `hover` move the cursor and send the button messages, which the UI systems read as for a mouse; `press`, `key_down` and `key_up` send keys, `type_text` characters, `scroll` the wheel. `click`, `hover` and `scroll` also send the window events that `bevy_picking` reads, so the `ui_widgets` work headless, and the keys carry their logical key (`Key::Enter`, `Key::ArrowLeft`, ...) as well as their physical one. A test never calls a system or changes a resource to do what a player does.
- **Waits**: a click is not a transition, so a test waits for its result with `wait_for(&locator, SCREEN)` or `wait_until("what", timeout, |world| ...)`. `SCREEN` (2 s) is for the screens, `STARTUP` (10 s) for the first screen of a client, slower to come on a busy machine, and `SERVER` (180 s) for what goes through the integrated server (loading a world, a chat message). A wait times out only once it has also run 30 frames (`LEAST_FRAMES`): a client slowed by a loaded machine may draw the few frames a click takes in more than 2 s. A wait that times out, or a `get` that finds nothing, fails with the locator (or the description) it waited for, the texts visible on screen, and the line of the test; nothing hangs, and a watchdog aborts the whole test process, naming the test, when a harness lives longer than 300 s.
- **A loaded machine**: the suites run beside each other and beside builds, so a test must pass however slow the machine is, and fail only on a bug. A deadline is there to turn a hang into a failure, never to time the game: it is far above what a loaded machine takes (`SERVER`; 60 s in the server's tests), and a test that passes never waits for it. What the game does in time is counted in ticks or frames, not in seconds of the machine. A test that looks at the client while the server's clock runs (a shot of the camera, a countdown) holds that clock (`server::ServerClock`, through `ServerOptions::clock`) and lets it through a tick at a time until the client shows what is looked at (`step_until` in `client/src/e2e/staging.rs`). A server held this way goes on sending: a server whose time stood would send nothing, and its clients would drop it after 15 s. The threads that make the chunks of a solo server give way to every other at the normal priority, which on a loaded machine left them without a turn for minutes: a test that starts a solo server first calls `server::testing::generation_at_full_priority()` (the e2e harness does).
- **Slow machine**: `E2E_TIMEOUT_SCALE=3` multiplies every wait of the e2e tests and of the goldens (`wait_for`, `wait_until`, `SCREEN`, `STARTUP`, `SERVER`, the loading of the goldens; never the time a test plays for); 1 by default, and when not a number above 0.

A test is a few lines:

```rust
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn singleplayer_opens_the_world_list() {
    let mut h = Harness::new();
    h.wait_for(&L::text("Singleplayer"), STARTUP);
    h.click(&L::text("Singleplayer"));
    h.wait_for(&L::text("Worlds"), SCREEN);
    assert_eq!(h.menu_state(), MenuState::Solo);
}
```

- **Goldens**: `h.assert_screenshot("menu_main")` compares the screen with `client/tests/golden/menu_main.png`, as described in "UI screenshots": `UPDATE_GOLDEN=1 cargo test -p client --lib -- --exact <test>` rewrites the one of that test. `h.assert_screenshot_of(&locator, "name")` compares only the frame of the element the locator finds: prefer it for a dialog or a panel, whose golden then does not change with the screen behind it.
- **Review snapshots**: `h.snapshot("name")` saves the screen as `target/ui-snapshots/<test>/<name>_<width>x<height>.png` when `UI_SNAPSHOTS=1`, and does nothing otherwise. The ignored test `every_screen_at_three_resolutions` saves every screen at 800x600, 1280x720 and 1920x1080 (99 files): run `UI_SNAPSHOTS=1 cargo test -p client review -- --ignored` and look at them after a change of the UI.
- **What a test freezes**: only the behaviour we want. A known defect is not frozen by a test that passes with it: its test is written with the intended behaviour, `#[ignore = "defect: ..."]`, and enabled by the commit that fixes it.
