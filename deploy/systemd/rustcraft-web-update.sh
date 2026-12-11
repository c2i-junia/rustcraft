#!/bin/bash
# Installs the browser game that rustcraft.dev serves at /play/. Run every 2 minutes by
# `rustcraft-web-update.timer`. The CI builds the page at each push of main that changes it
# (.github/workflows/web.yml) and publishes it to the release `web-builds` of the repository,
# one build per network protocol: `rustcraft-web-<hash>.json` (the build's version.json, with
# the name, size and SHA-256 of its archive) names the newest build of main whose PROTOCOL_HASH
# is <hash>. This script installs the build of the protocol the official server speaks, so that
# the page always joins it: a change of the client alone goes out once built, a change of the
# protocol waits until the server runs it, and a rollback of the server takes the page back too.
#
# Each run, in order (the first that stops it ends the run):
#   - paused: the file `paused` exists in WEB_ROOT;
#   - the protocol of the official server: that of `built`, the commit of the running images
#     (rustcraft-update.sh writes it at the end of each update and rollback), counted from the
#     `crates/protocol/changes/` of that commit in the checkout, as the build counts
#     PROTOCOL_ID and PROTOCOL_HASH (`crates/protocol/src/version.rs`);
#   - the build of that protocol: `rustcraft-web-<hash>.json`. When none is published (it was
#     never built, or pruned), the newest release of that protocol kept in `releases/` is used,
#     if any; the one already installed ends the run;
#   - a release of that commit kept in `releases/` is switched to at once. Otherwise its archive
#     is downloaded, checked (its size and SHA-256, then its version.json: the commit and the
#     protocol), and unpacked to `releases/<commit>/` (regular files and folders only);
#   - `current`, the folder Caddy serves, becomes a link to it in one rename, and the releases
#     past the newest WEB_KEEP (3) are removed, never the current one.
# It restarts nothing: Caddy serves the new files at the next request. A run with nothing new
# reads `built`, lists one folder of git and fetches one small JSON. A decision is written once,
# not at each run, to `update.log` in WEB_ROOT (date, event, commit, details) and to the journal
# (`journalctl -u rustcraft-web-update`).
#
#   rustcraft-web-update.sh                    one run, as the timer does
#   rustcraft-web-update.sh --dry-run          says what it would do, writes nothing (it fetches
#                                              the JSON, not the archive)
#   rustcraft-web-update.sh --protocol-of REV  prints the PROTOCOL_ID and PROTOCOL_HASH of the
#                                              commit REV of the checkout (`151 0x…`), as `cargo
#                                              xtask protocol --print` does: the CI compares them
#
# A test on another machine: WEB_ROOT, STATE (a folder with a `built` file), REPO (a checkout)
# and WEB_SOURCE set to a `file://` folder holding the JSON and the archive.
#
# Roll back (web/play/README.md, "Deploy"): `touch /srv/rustcraft-play/paused`, then point
# `current` at another folder of `releases/`; `rm` the file to resume.
#
# Environment (/etc/default/rustcraft-update, the updaters' file): REPO (/srv/rustcraft-hub),
# STATE (/var/lib/rustcraft-update), WEB_ROOT (/srv/rustcraft-play), WEB_SOURCE (the release's
# download URL, https://github.com/rustcraft-dev/rustcraft/releases/download/web-builds), WEB_KEEP (3).
set -euo pipefail

repo=${REPO:-/srv/rustcraft-hub}
state=${STATE:-/var/lib/rustcraft-update}
root=${WEB_ROOT:-/srv/rustcraft-play}
source=${WEB_SOURCE:-https://github.com/rustcraft-dev/rustcraft/releases/download/web-builds}
keep=${WEB_KEEP:-3}

log=$root/update.log
last=$root/.last
dry_run=
cleanup=()
trap 'rm -rf "${cleanup[@]}"' EXIT

# A line to the log and the journal: $1 the event, $2 the commit, the rest the details.
note() {
    local event=$1 commit=$2
    shift 2
    echo "$event ${commit:0:8} $*"
    [[ -n $dry_run ]] && return 0
    printf '%s\t%s\t%s\t%s\n' "$(date -Iseconds)" "$event" "${commit:0:8}" "$*" >> "$log"
}

# As `note`, but only when the decision changed since the last run: $1 is its key.
once() {
    local key=$1
    shift
    if [[ $(cat "$last" 2> /dev/null || true) == "$key" ]]; then
        echo "(as before) $1 ${2:0:8}"
        return 0
    fi
    note "$@"
    [[ -n $dry_run ]] || printf '%s' "$key" > "$last"
}

# The PROTOCOL_ID and PROTOCOL_HASH (`151 0x…`) of the commit $1 of the checkout: the names in
# its `crates/protocol/changes/` but the README, counted and hashed as
# `crates/protocol/src/version.rs` does (FNV-1a over the sorted names, each closed by a line
# feed).
protocol_of() {
    git -C "$repo" ls-tree -z --name-only "$1^{commit}" -- crates/protocol/changes/ |
        python3 -I -c '
import re, sys
paths = [p for p in sys.stdin.buffer.read().split(b"\0") if p]
# sorted as bytes, as Rust sorts the names (str compares their UTF-8 bytes)
names = sorted(p.rsplit(b"/", 1)[-1] for p in paths if not p.endswith(b"/README.md"))
if not names:
    sys.exit("no crates/protocol/changes/ in that commit")
stray = [n.decode(errors="replace") for n in names if not n.endswith(b".md")]
if stray:
    sys.exit(f"not a change: {stray[0]}")
baselines = [m.group(1) for n in names if (m := re.fullmatch(rb"0001-baseline-([0-9]{1,18})\.md", n))]
if len(baselines) != 1:
    sys.exit(f"{len(baselines)} baselines in crates/protocol/changes/, 1 wanted")
fnv = 0xCBF29CE484222325
for name in names:
    for byte in name + b"\n":
        fnv = ((fnv ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
print(int(baselines[0]) - 1 + len(names), f"{fnv:#018x}")
'
}

# Downloads $1 of the source to $2, in at most $3 seconds.
fetch() {
    curl -fsSL --proto '=https,file' --retry 2 -m "$3" -o "$2" "$source/$1"
}

# The fields of the JSON of a build $1: commit, protocol hash, archive, its SHA-256, its size.
read_build() {
    python3 -I - "$1" << 'EOF'
import json, re, sys
build = json.load(open(sys.argv[1]))
fields = [str(build.get(k, "")) for k in ("commit", "protocol_hash", "archive", "sha256", "size")]
patterns = [r"[0-9a-f]{40}", r"0x[0-9a-f]{16}", r"[A-Za-z0-9][A-Za-z0-9._-]*", r"[0-9a-f]{64}", r"[0-9]+"]
if not all(re.fullmatch(p, f) for p, f in zip(patterns, fields)):
    sys.exit(f"{sys.argv[1]}: not the JSON of a build: {fields}")
print(*fields)
EOF
}

# Whether the folder $1 is a whole release of the commit $2 and the protocol $3: its version.json
# says so, and it has its index.html.
release_of() {
    [[ -f $1/index.html && -f $1/version.json ]] || return 1
    python3 -I - "$1/version.json" "$2" "$3" << 'EOF'
import json, sys
path, commit, protocol = sys.argv[1:]
try:
    version = json.load(open(path))
except (OSError, ValueError):
    sys.exit(1)
sys.exit(0 if version.get("commit") == commit and version.get("protocol_hash") == protocol else 1)
EOF
}

# The commit of the newest release kept in `releases/` whose protocol is $1, or nothing.
kept_release_of() {
    local dir commit
    while read -r dir; do
        commit=${dir##*/}
        if release_of "$dir" "$commit" "$1"; then
            printf '%s' "$commit"
            return
        fi
    done < <(releases_newest_first)
}

releases_newest_first() {
    [[ -d $root/releases ]] || return 0
    find "$root/releases" -mindepth 1 -maxdepth 1 -type d -regextype posix-extended \
        -regex '.*/[0-9a-f]{40}' -printf '%T@ %p\n' | sort -rn | cut -d' ' -f2-
}

# Downloads to the folder $6 the archive $2 of the commit $1, checks it against its SHA-256 $3,
# its size $4 and, inside, its version.json against the protocol $5, and unpacks it to
# `releases/<commit>`. What failed is printed.
download_release() {
    local commit=$1 archive=$2 sha=$3 size=$4 protocol=$5 part=$6 got
    if ! fetch "$archive" "$part/site.tar.gz" 900 2> "$part/error"; then
        echo "download of $archive: $(tail -n 1 "$part/error")"
        return 1
    fi
    got=$(stat -c %s "$part/site.tar.gz")
    if [[ $got != "$size" ]]; then
        echo "$archive is $got bytes, $size expected"
        return 1
    fi
    got=$(sha256sum "$part/site.tar.gz" | cut -d' ' -f1)
    if [[ $got != "$sha" ]]; then
        echo "$archive has the SHA-256 $got, $sha expected"
        return 1
    fi
    # Only regular files and folders, under the folder: no link, no device; the `data` filter
    # refuses a `..` path and puts an absolute one under the folder
    if ! python3 -I - "$part/site.tar.gz" "$part/site" 2> "$part/error" << 'PY'
import sys, tarfile
archive, dest = sys.argv[1:]
with tarfile.open(archive, "r:gz") as tar:
    members = tar.getmembers()
    odd = [m.name for m in members if not (m.isfile() or m.isdir())]
    if odd:
        sys.exit(f"not a file nor a folder: {odd[0]}")
    tar.extractall(dest, members=members, filter="data")
PY
    then
        echo "$archive: $(tail -n 1 "$part/error")"
        return 1
    fi
    if ! release_of "$part/site" "$commit" "$protocol"; then
        echo "$archive: no index.html, or its version.json is not of ${commit:0:8} and $protocol"
        return 1
    fi
    chmod -R u=rwX,go=rX "$part/site" && mv -T "$part/site" "$root/releases/$commit"
}

# Makes `current` the release of the commit $1, in one rename.
switch_to() {
    ln -sfn "releases/$1" "$root/.current.new"
    mv -T "$root/.current.new" "$root/current"
}

# Removes the releases past the newest `keep`, never the current one.
prune() {
    local current=$1 dir n=0
    while read -r dir; do
        n=$((n + 1))
        ((n > keep)) && [[ ${dir##*/} != "$current" ]] || continue
        rm -rf "$dir"
        note pruned "${dir##*/}" "keeping the newest $keep"
    done < <(releases_newest_first)
}

main() {
    case ${1:-} in
        --protocol-of)
            [[ $# == 2 ]] || {
                echo "usage: $0 --protocol-of REV" >&2
                return 2
            }
            protocol_of "$2"
            return
            ;;
        --dry-run) dry_run=1 ;;
        '') ;;
        *)
            echo "usage: $0 [--dry-run | --protocol-of REV]" >&2
            return 2
            ;;
    esac

    if [[ -z $dry_run ]]; then
        install -d -m 755 "$root" "$root/releases"
        exec 8> "$root/.lock"
        flock -n 8 || return 0
        # what a run killed midway left
        rm -rf "$root/releases"/.incoming.* "$root/.current.new"
    fi

    if [[ -e $root/paused ]]; then
        once paused paused - "since $(date -Iseconds -r "$root/paused"): rm $root/paused to resume"
        return
    fi

    local built live id protocol
    built=$(cat "$state/built" 2> /dev/null || true)
    if [[ -z $built ]] || ! live=$(protocol_of "$built" 2>&1); then
        once "no-built $built" no-protocol "${built:--}" \
            "the protocol of the official server is not known: ${live:-no $state/built}"
        return
    fi
    read -r id protocol <<< "$live"

    local current=
    current=$(readlink "$root/current" 2> /dev/null || true)
    current=${current##*/}

    local tmp commit= p_hash archive= sha size
    tmp=$(mktemp -d)
    cleanup+=("$tmp")
    if fetch "rustcraft-web-${protocol#0x}.json" "$tmp/build.json" 30 2> "$tmp/error"; then
        if ! read -r commit p_hash archive sha size < <(read_build "$tmp/build.json" 2> "$tmp/error"); then
            once "unreadable $protocol" failed - "rustcraft-web-${protocol#0x}.json: $(tail -n 1 "$tmp/error")"
            return 1
        fi
        if [[ $p_hash != "$protocol" ]]; then
            once "mismatch $protocol" failed "$commit" "rustcraft-web-${protocol#0x}.json is of the protocol $p_hash"
            return 1
        fi
    else
        # none published for this protocol (or the source does not answer): one kept here
        commit=$(kept_release_of "$protocol")
        if [[ -z $commit ]]; then
            once "none $protocol" no-build - "no build of protocol $id ($protocol), the official server's, published or kept: $(tail -n 1 "$tmp/error")"
            return
        fi
    fi

    if [[ $commit == "$current" ]]; then
        once "current $commit" current "$commit" "the build of protocol $id ($protocol), the official server's"
        return
    fi
    local release=$root/releases/$commit
    if [[ -n $dry_run ]]; then
        local how="download $archive"
        release_of "$release" "$commit" "$protocol" && how="switch to releases/$commit"
        echo "would $how: ${commit:0:8} of protocol $id ($protocol) in place of ${current:-nothing}"
        return
    fi

    local event=switched
    if ! release_of "$release" "$commit" "$protocol"; then
        if [[ -z $archive ]]; then
            once "gone $commit" failed "$commit" "its release in $root/releases is not whole"
            return 1
        fi
        local part reason
        part=$(mktemp -d "$root/releases/.incoming.XXXXXX")
        cleanup+=("$part")
        rm -rf "$release"
        if ! reason=$(download_release "$commit" "$archive" "$sha" "$size" "$protocol" "$part"); then
            once "failed $commit $reason" failed "$commit" "${reason:-the release could not be put in place}"
            return 1
        fi
        event=installed
    fi
    # the newest, for prune
    touch "$release"
    switch_to "$commit"
    local was=${current:0:8}
    note "$event" "$commit" "protocol $id ($protocol), in place of ${was:-nothing}"
    printf 'current %s' "$commit" > "$last"
    prune "$commit"
}

main "$@"
