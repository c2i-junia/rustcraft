# Update the golden screenshots

The goldens are the screenshots of the UI in `client/tests/golden/` that the tests of the client
compare with what they draw. They only report a difference; no new one is added. This page says
how they work and when to rewrite one.

## How they work
On Linux, the tests also draw the UI off screen and compare it with the golden screenshots of `client/tests/golden/`. They draw with lavapipe, the software renderer of Mesa (`vulkan-swrast` on Arch, `mesa-vulkan-drivers` on Ubuntu/Debian and Fedora), so that every machine draws the same pixels.

- **The goldens only report.** A golden that differs writes `<name>.actual.png` and `<name>.diff.png` and prints `golden <name>: N pixels differ (report only)`, without failing the test; each difference is also listed in `target/golden-report.tsv`, and the CI shows that list in the summary of its run. `GOLDEN=strict` makes a difference fail the test, as before. They broke the CI at each change of the content without catching a bug: one of them was rewritten 18 times in two days.
- **No new golden.** A test checks the UI by its structure (`h.assert_layout_sane()`, [Write an end-to-end test](./write-an-e2e-test.md)), and you look at the screens yourself with the review snapshots. `tools/dev/test-hygiene.sh` refuses a new file in `client/tests/golden/`. The goldens of content were removed: the whole catalog of the item browser and the pages of content of the Codex.
- After a deliberate change of the UI, a golden that differs may be rewritten, only those of the tests that show it: `UPDATE_GOLDEN=1 cargo test -p client --lib -- --exact <full name of the test>` (one `--exact` name per test, as `ui::hud::inventory::goldens::the_inventory_crafts_in_a_2x2_grid`). A wide filter such as `golden` rewrites every golden that differs, those of other changes in progress included. Look at each image rewritten before committing it.
- The end-to-end clients show a plain colour instead of the panorama of the main menu (`PlainPanorama`), so that the goldens of the menus do not change with its pictures. Only `menu_main` shows the real one (`Options::real_panorama`), always the Abyss's (`HeldPanorama`), where the game picks a place at random: it is the golden to rewrite when that panorama changes.
- The goldens of the inventory and of the item browser list a fixed few items in the catalog (`CatalogItems::for_pictures`), not the whole content, so that adding an item moves none of them. An item or a texture more can still move an icon of the item atlas: that is reported, not failed.
- `<name>.diff.png` shows the differing pixels in red, next to the golden. The CI uploads the `.actual.png` and `.diff.png` of its run as artifacts (one per job of the client's tests).
