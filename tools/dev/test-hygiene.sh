#!/usr/bin/env bash
# Refuses a diff that adds a fragile test ("Writing tests" in AGENTS.md), in well under a second
# and without cargo. `just prepush` and the CI's job `test-hygiene` run it.
#
# Usage: tools/dev/test-hygiene.sh [BASE]
# BASE defaults to `git merge-base HEAD origin/main`, as in tools/dev/prepush.sh. The diff examined
# goes from BASE to the working tree (the commits since BASE, the index and the unstaged changes),
# plus the untracked files. Only the added lines count; an added line identical to a removed one
# of the same diff (a line moved) does not. Refused:
#
# - a new file under client/tests/golden/ (a golden screenshot);
# - in a .rs file, a call of `assert_screenshot` or `assert_screenshot_of`;
# - in a .rs file, an `assert_eq!(` with `.len()` or `.count()` and a literal number of 10 or more
#   on the same line (a count copied from today's content);
# - in a .rs file of client/src/e2e/, `L::text("` or `L::text_containing("` (a locator by a literal
#   English text).
#
# Refused as well, whatever the diff: a test named one by one in .config/nextest.toml (the smoke
# profile's `test(=e2e::...)`) that is no `fn` of its module under client/src/e2e/ any more.
#
# The rules on .rs files skip the comment lines (`//`, `///`, `//!`). A line that carries
# `// hygiene: <reason>` passes. Exit status: 0 passes, 1 refused, 2 usage error.
# tools/dev/test-hygiene-selftest.sh tests the rules.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

if [ $# -gt 1 ]; then
    echo "usage: $0 [BASE]" >&2
    exit 2
fi
if [ $# -eq 1 ]; then
    base=$1
else
    base=$(git merge-base HEAD origin/main 2>/dev/null || git rev-parse HEAD)
fi
if ! git rev-parse --verify --quiet "$base^{commit}" >/dev/null; then
    echo "test-hygiene: unknown base '$base'" >&2
    exit 2
fi

untracked=$(git ls-files --others --exclude-standard)

# The diff, with no context: the tracked changes since the base, then each untracked file as an
# addition (`git diff --no-index` exits 1 when the files differ).
diff_text=$(
    git diff -U0 --no-color --no-ext-diff -M "$base" --
    if [ -n "$untracked" ]; then
        while IFS= read -r f; do
            git diff --no-index -U0 --no-color --no-ext-diff -- /dev/null "$f" || true
        done <<< "$untracked"
    fi
)

new_goldens=$(
    {
        git diff --name-only --diff-filter=A -M "$base" --
        printf '%s\n' "$untracked"
    } | grep -E '^client/tests/golden/.*\.png$' | sort -u || true
)

problems=$(
    {
        while IFS= read -r f; do
            [ -n "$f" ] && printf '%s:1: new golden screenshot (no new golden: look at review snapshots instead)\n' "$f"
        done <<< "$new_goldens"
        awk '
            function trim(s) { sub(/^[ \t]+/, "", s); sub(/[ \t]+$/, "", s); return s }
            # Whether the first two arguments of the `assert_eq!(` of the line are a literal
            # number of 10 or more and an expression with `.len()` or `.count()`. The arguments
            # are split at the commas outside brackets and strings.
            function literal_count(s,    i, c, depth, instr, nargs, args) {
                s = substr(s, index(s, "assert_eq!(") + 11)
                depth = 0; instr = 0; nargs = 1; args[1] = ""
                for (i = 1; i <= length(s); i++) {
                    c = substr(s, i, 1)
                    if (instr) {
                        if (c == "\\") { args[nargs] = args[nargs] c substr(s, i + 1, 1); i++; continue }
                        if (c == "\"") instr = 0
                    } else if (c == "\"") instr = 1
                    else if (index("([{", c)) depth++
                    else if (index(")]}", c)) { if (depth == 0) break; depth-- }
                    else if (c == "," && depth == 0) { if (++nargs > 2) break; args[nargs] = ""; continue }
                    args[nargs] = args[nargs] c
                }
                if (nargs < 2) return 0
                for (i = 1; i <= 2; i++) {
                    if (trim(args[i]) ~ /^[1-9][0-9_]*[0-9](usize|u8|u16|u32|u64|i32|i64)?$/ &&
                        args[3 - i] ~ /\.(len|count)\(\)/)
                        return 1
                }
                return 0
            }
            # First pass: the removed lines, to recognise a moved line.
            FNR == NR {
                if ($0 ~ /^-/ && $0 !~ /^--- /) removed[trim(substr($0, 2))] = 1
                next
            }
            /^\+\+\+ / {
                file = substr($0, 5)
                sub(/^b\//, "", file)
                next
            }
            /^@@ / {
                # @@ -a,b +c,d @@: the next added line is line c of the new file.
                match($0, /\+[0-9]+/)
                line = substr($0, RSTART + 1, RLENGTH - 1) + 0
                next
            }
            /^\+/ {
                text = substr($0, 2)
                n = line++
                t = trim(text)
                if (file !~ /\.rs$/ || t == "" || t in removed) next
                if (t ~ /^\/\//) next
                if (text ~ /\/\/[ \t]*hygiene:[ \t]*[^ \t]/) next
                rule = ""
                if (text ~ /assert_screenshot(_of)?[ \t]*\(/ && text !~ /fn[ \t]+assert_screenshot/) {
                    rule = "screenshot assertion (check the structure instead: h.assert_layout_sane())"
                } else if (text ~ /assert_eq!\(/ && literal_count(text)) {
                    rule = "literal count of content (assert a property, or read the count from the data)"
                }
                if (rule == "" && file ~ /^client\/src\/e2e\// && text ~ /L::text(_containing)?\("/)
                    rule = "locator by a literal text (use L::role, L::name, L::marker or L::lang)"
                if (rule != "") printf "%s:%d: %s\n    %s\n", file, n, rule, t
            }
        ' <(printf '%s\n' "$diff_text") <(printf '%s\n' "$diff_text")
    }
)

# The tests that .config/nextest.toml names one by one (`test(=e2e::<module>::...::<name>)`, the
# smoke profile): each must still be a `fn` of its module under client/src/e2e/. Nextest skips a
# name that matches nothing without a word, so a renamed test would silently leave the smoke run.
dangling=$(
    { grep -oE 'test\(=e2e::[A-Za-z0-9_:]+\)' .config/nextest.toml 2>/dev/null || true; } |
        while IFS= read -r entry; do
            path=${entry#test(=e2e::}
            path=${path%)}
            module=${path%%::*}
            name=${path##*::}
            if ! grep -rqE "fn[[:space:]]+$name[[:space:]]*[(<]" \
                "client/src/e2e/$module.rs" "client/src/e2e/$module" 2>/dev/null; then
                printf '.config/nextest.toml: e2e::%s is no test of client/src/e2e/ (renamed or removed?)\n' "$path"
            fi
        done
)
if [ -n "$dangling" ]; then
    printf '%s\n' "$dangling" >&2
    echo "test-hygiene: refused. Follow the rename of these tests in .config/nextest.toml." >&2
fi

if [ -n "$problems" ]; then
    printf '%s\n' "$problems" >&2
    cat >&2 <<'EOF'
test-hygiene: refused. These lines add a test that fails when the content changes without a bug.
Rewrite them as described in "Writing tests" of AGENTS.md (AGENTS.md#writing-tests). A line that
must stay takes `// hygiene: <reason>`, with a reason a reviewer would accept.
EOF
    exit 1
fi
[ -z "$dangling" ] || exit 1
echo "test-hygiene: ok" >&2
