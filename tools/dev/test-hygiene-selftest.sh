#!/usr/bin/env bash
# Tests tools/dev/test-hygiene.sh on a throwaway git repository: each case commits a base, applies a
# change (committed, staged, unstaged or untracked) and checks whether the script refuses it.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/test-hygiene.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

failures=0
# case NAME EXPECTED(pass|refuse) HOW(commit|stage|edit|untracked) FILE CONTENT [BASE_CONTENT]
case_() {
    local name=$1 expected=$2 how=$3 file=$4 content=$5 base_content=${6-}
    local repo="$tmp/$name"
    git init -q "$repo"
    git -C "$repo" config user.email t@t
    git -C "$repo" config user.name t
    mkdir -p "$repo/$(dirname "$file")"
    if [ -n "$base_content" ]; then printf '%s\n' "$base_content" > "$repo/$file"; fi
    git -C "$repo" commit -q --allow-empty -m base
    git -C "$repo" add -A && git -C "$repo" commit -q --allow-empty -m base2
    local base
    base=$(git -C "$repo" rev-parse HEAD)
    printf '%s\n' "$content" > "$repo/$file"
    case $how in
        commit) git -C "$repo" add -A && git -C "$repo" commit -q -m change ;;
        stage) git -C "$repo" add -A ;;
        edit | untracked) ;;
    esac
    local got=pass
    (cd "$repo" && "$script" "$base" 2>"$tmp/$name.err") || got=refuse
    if [ "$got" = "$expected" ]; then
        echo "ok    $name"
    else
        echo "FAIL  $name: expected $expected, got $got" >&2
        sed 's/^/      /' "$tmp/$name.err" >&2
        failures=$((failures + 1))
    fi
}

png=$'\x89PNG fake'
# Goldens
case_ golden_committed refuse commit client/tests/golden/menu.png "$png"
case_ golden_untracked refuse untracked client/tests/golden/new.png "$png"
case_ golden_modified pass commit client/tests/golden/menu.png "$png 2" "$png"
case_ png_elsewhere pass commit data/textures/item.png "$png"
# Screenshot assertions
case_ screenshot_committed refuse commit client/src/ui/a.rs '    h.assert_screenshot("menu_main");'
case_ screenshot_of_staged refuse stage client/src/ui/a.rs '    h.assert_screenshot_of(&L::name("X"), "x");'
case_ screenshot_unstaged refuse edit client/src/ui/a.rs '    h.assert_screenshot("a");' 'fn a() {}'
case_ screenshot_definition pass commit client/src/e2e/golden.rs '    pub fn assert_screenshot(&mut self, name: &str) {'
case_ screenshot_comment pass commit client/src/ui/a.rs '    /// Calls h.assert_screenshot("menu_main").'
case_ screenshot_in_markdown pass commit docs/how-to/update-goldens.md '`h.assert_screenshot("menu_main")`'
case_ screenshot_excused refuse commit client/src/ui/a.rs '    h.assert_screenshot("a"); // hygiene:'
case_ screenshot_excused_reason pass commit client/src/ui/a.rs '    h.assert_screenshot("a"); // hygiene: the logo is the point of the test'
case_ screenshot_moved pass commit client/src/ui/a.rs $'fn b() {}\n    h.assert_screenshot("a");' $'    h.assert_screenshot("a");\nfn b() {}'
case_ screenshot_removed pass commit client/src/ui/a.rs 'fn a() {}' $'fn a() {}\n    h.assert_screenshot("a");'
# Literal counts
case_ count_len_24 refuse commit shared/src/a.rs '    assert_eq!(items.len(), 24);'
case_ count_count_first refuse commit shared/src/a.rs '    assert_eq!(10, mobs.iter().count());'
case_ count_suffix refuse commit shared/src/a.rs '    assert_eq!(items.len(), 128usize);'
case_ count_underscore refuse commit shared/src/a.rs '    assert_eq!(blocks.len(), 1_000);'
case_ count_small pass commit shared/src/a.rs '    assert_eq!(items.len(), 2);'
case_ count_nine pass commit shared/src/a.rs '    assert_eq!(items.len(), 9);'
case_ count_const pass commit shared/src/a.rs '    assert_eq!(items.len(), MAX_SLOTS);'
case_ count_index pass commit shared/src/a.rs '    assert_eq!(rows[12].len(), cols.len());'
case_ count_float pass commit shared/src/a.rs '    assert_eq!(v.len(), 3); let x = 10.5;'
case_ count_nested_literal pass commit shared/src/a.rs '    assert_eq!(other.take(view(126), true).len(), 1);'
case_ count_with_message refuse commit shared/src/a.rs '    assert_eq!(needles(shape).len(), 11, "{site:?}, (a)");'
case_ count_string_comma pass commit shared/src/a.rs '    assert_eq!(f("a, 12").len(), 3);'
case_ count_vec_literal pass commit shared/src/a.rs '    assert_eq!(v.len(), [12, 13].len());'
case_ number_without_len pass commit shared/src/a.rs '    assert_eq!(speed, 12);'
case_ count_in_markdown pass commit AGENTS.md '- a literal count (`assert_eq!(items.len(), 24)`)'
case_ count_excused pass commit shared/src/a.rs '    assert_eq!(chunk.len(), 4096); // hygiene: the size of a chunk is the format'
# Text locators
case_ text_locator_e2e refuse commit client/src/e2e/menu.rs '    h.click(&L::text("Singleplayer"));'
case_ text_containing_e2e refuse untracked client/src/e2e/new.rs '    h.wait_for(&L::text_containing("Respawn"), SCREEN);'
case_ text_locator_variable pass commit client/src/e2e/menu.rs '    h.click(&L::text(&world_name));'
case_ text_locator_outside_e2e pass commit client/src/ui/a.rs '    h.click(&L::text("Play"));'
case_ lang_locator pass commit client/src/e2e/menu.rs '    h.click(&L::lang("menu.singleplayer"));'
case_ text_locator_excused pass commit client/src/e2e/menu.rs '    h.click(&L::text("My world")); // hygiene: a name the test typed'

if [ "$failures" -ne 0 ]; then
    echo "test-hygiene-selftest: $failures case(s) failed" >&2
    exit 1
fi
echo "test-hygiene-selftest: ok"
