#!/bin/bash
# Writes the state of the codebase that rustcraft.dev/code/ shows: lines by language and by
# folder, commits, lines added and removed over the last day, week and month, the history of
# each day. Run every 2 minutes by `rustcraft-codebase.timer` (web/site/README.md, "The code
# page").
#
# Each run fetches `main` into a bare mirror of its own (it never touches the checkout the
# updaters deploy from), then runs `tools/dev/codebase_stats.py` as `main` has it, read from the
# mirror, so that what is counted follows the repository without installing anything. The
# script keeps its counts of files and commits in a cache beside the mirror: a run with nothing
# new takes a fraction of a second, the first one a few seconds. The JSON is written to a
# temporary file and renamed: Caddy never serves half of it. A failed fetch keeps the mirror as
# it was and still writes the JSON, whose windows (the last 24 hours...) move with the clock.
#
# Environment (/etc/default/rustcraft-update, the updaters' file): CODEBASE_STATE
# (/var/lib/rustcraft-codebase, the mirror and the cache), CODEBASE_OUT
# (/srv/rustcraft-codebase/codebase.json, which Caddy serves), CODEBASE_SOURCE (the repository's
# URL), CODEBASE_BRANCH (main; another for a test).
set -euo pipefail

state=${CODEBASE_STATE:-/var/lib/rustcraft-codebase}
out=${CODEBASE_OUT:-/srv/rustcraft-codebase/codebase.json}
source=${CODEBASE_SOURCE:-https://github.com/rustcraft-dev/rustcraft.git}
branch=${CODEBASE_BRANCH:-main}
mirror=$state/repo.git

install -d -m 755 "$state" "$(dirname "$out")"
exec 8> "$state/.lock"
flock -n 8 || exit 0

if [[ ! -d $mirror ]]; then
    rm -rf "$mirror.part"
    git clone --quiet --bare --single-branch --branch "$branch" "$source" "$mirror.part"
    mv -T "$mirror.part" "$mirror"
fi
if ! timeout 120 git -C "$mirror" fetch --quiet --no-tags "$source" "+refs/heads/$branch:refs/heads/$branch"; then
    echo "fetch of $source failed: the stats are of the main fetched before" >&2
fi

script=$(mktemp)
trap 'rm -f "$script"' EXIT
git -C "$mirror" show "$branch:tools/dev/codebase_stats.py" > "$script"
python3 -I "$script" --repo "$mirror" --rev "$branch" --cache "$state/cache.json" --json "$out"
