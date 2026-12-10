# Write an end-to-end test

The tests in `client/src/e2e/` run the whole client headless, with the same wiring as the game (`app::add_client`), and drive it like a player: they find elements on screen, click, type, and read what is drawn. They need no window, but, like the golden screenshots, they draw with lavapipe ([Update the goldens](./update-goldens.md)) and are ignored on other systems than Linux. Each `Harness` has its own temporary game folder and no fixed network port, so tests run in parallel, at most half the cores' worth of them running clients at once (more only take the cores from one another); in game, they go through the real integrated server.

- **Locators** (`Locator`, imported as `L`) find what a player sees without freezing its words, in this order: `L::role(Role::Button, ...)`, the accessibility role and label every new widget carries; `L::name("ChatRoot")`, the `Name` of the element; `L::marker::<Hotbar>()`, a component; `L::lang("home.singleplayer")`, the text of a key of `assets/lang/` in the language of the test's client. The whole text must be the key's, its parameters (`{name}`, `{0}`, colour tags) standing for anything, alone or after the key that does it ("[G] Respawn" for `death.respawn`); a key no language file has fails at once, and a failure names the key and its text. `L::role_lang(Role::Button, "pause.back")` finds a widget by the key of its label. `L::text("...")` is only for a text the test made itself (the name of a world it typed, a chat message it sent): an English text of the game changes with its wording, and `tools/dev/test-hygiene.sh` refuses a literal one in `client/src/e2e/`. `L::row("My world")` is the row of a text, and `locator.within(scope)` restricts a locator to the descendants of another. Hidden elements are never found, and a text made of spans is matched on its whole content. `L::text` and `L::text_containing` match displayed texts only, never the value of a text field: read a field with `h.value_of::<Marker>()`.
- **Real input**: `click` and `hover` move the cursor and send the button messages, which the UI systems read as for a mouse; `press`, `key_down` and `key_up` send keys, `type_text` characters, `scroll` the wheel. `click`, `hover` and `scroll` also send the window events that `bevy_picking` reads, so the `ui_widgets` work headless, and the keys carry their logical key (`Key::Enter`, `Key::ArrowLeft`, ...) as well as their physical one. A test never calls a system or changes a resource to do what a player does.
- **Waits**: a click is not a transition, so a test waits for its result with `wait_for(&locator, SCREEN)` or `wait_until("what", timeout, |world| ...)`. `SCREEN` (2 s) is for the screens, `STARTUP` (10 s) for the first screen of a client, slower to come on a busy machine, and `SERVER` (180 s) for what goes through the integrated server (loading a world, a chat message). A wait times out only once it has also run 30 frames (`LEAST_FRAMES`): a client slowed by a loaded machine may draw the few frames a click takes in more than 2 s. A wait that times out, or a `get` that finds nothing, fails with the locator (or the description) it waited for, the texts visible on screen, and the line of the test; nothing hangs, and a watchdog aborts the whole test process, naming the test, when a harness lives longer than 300 s.
- **A loaded machine**: a test passes however slow the machine is, and fails only on a bug: its deadlines turn a hang into a failure, never time the game ("A loaded machine" in [Run the tests](./run-the-tests.md#a-loaded-machine)).
- **Slow machine**: `E2E_TIMEOUT_SCALE=3` multiplies every wait of the e2e tests and of the goldens (`wait_for`, `wait_until`, `SCREEN`, `STARTUP`, `SERVER`, the loading of the goldens; never the time a test plays for); 1 by default, and when not a number above 0.

A test is a few lines:

```rust
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn singleplayer_opens_the_world_list() {
    let mut h = Harness::new();
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.click(&L::lang("home.singleplayer"));
    h.wait_for(&L::lang("worlds.title"), SCREEN);
    assert_eq!(h.menu_state(), MenuState::Solo);
}
```

- **Layout, not pixels**: `h.assert_layout_sane()` checks the structure of the screen without a golden: every visible element lies inside the window, no two siblings overlap, no text is cut. Call it on each screen a test reaches. `h.assert_screenshot` and `h.assert_screenshot_of` remain for the existing goldens, which only report ([Update the goldens](./update-goldens.md)); a new test does not call them, and `tools/dev/test-hygiene.sh` refuses a diff that does.
- **Review snapshots**: `h.snapshot("name")` saves the screen as `target/ui-snapshots/<test>/<name>_<width>x<height>.png` when `UI_SNAPSHOTS=1`, and does nothing otherwise. The ignored test `every_screen_at_three_resolutions` saves every screen at 800x600, 1280x720 and 1920x1080 (99 files): run `UI_SNAPSHOTS=1 cargo test -p client review -- --ignored` and look at them after a change of the UI.
- **What a test freezes**: only the behaviour we want. A known defect is not frozen by a test that passes with it: its test is written with the intended behaviour, `#[ignore = "defect: ..."]`, and enabled by the commit that fixes it.

Run one with `cargo test -p client --lib -- <filter>` ([Run the tests](./run-the-tests.md)). Before writing one, read "Writing tests" in [AGENTS.md](../../AGENTS.md#writing-tests): a new screen or mode gets one smoke test in the profile `smoke` of `.config/nextest.toml`.
