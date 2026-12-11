#!/bin/bash
# Updates the hub and its worlds to the latest code of the branch, when an admin asks for it
# from the game (`POST /v1/update`). The hub leaves `request/update` in the update folder, and
# `rustcraft-update.path` starts this script through `rustcraft-update.service`.
#
# The steps, written to `status.json` in the update folder as they go (the hub serves it as
# `GET /v1/update`, and Caddy does while the hub restarts):
#   fetching      git fetch, then a fast-forward of the checkout, to the head of the branch or to
#                 the commit of the request (`"commit"`, which rustcraft-autoupdate.sh names:
#                 one of the branch's, which its CI passed on)
#   building      the images of the worlds, the hub and the agent, tagged `:next`, while the
#                 hub and the worlds keep running: the official server stays open
#   saving_worlds the running worlds are stopped: their servers save as they stop. From this
#                 step to the end the hub starts none (it reads this status), so that none runs
#                 the old image once the new hub runs
#   restarting    a dump of the database when the update brings migrations, the `:next` images
#                 become the current ones (the current ones `:previous`), and Compose restarts
#                 the hub and the agent
#   checking      the hub must answer /healthz within 2 minutes
# The server is closed from `saving_worlds` to the end only: a few seconds, a few more with
# migrations, against the minutes of the build when it came first. A failure before
# `restarting` changes nothing but the checkout, which goes back (worlds stopped by
# `saving_worlds` start again on the current images, as players ask for them). A failure after
# puts the `:previous` images back, restores the dump when the update brought migrations, and
# restarts the hub on them (`"reverted": true`). Either way the status is `failed`, with the
# step and the last lines of the log.
#
# An update that changes none of the hub's files (`HUB_PATHS`, below) since the hub's images
# were built (`hub_commit`) has no other step than `fetching` and `building`, which builds the
# worlds' image alone and makes it the current one: the hub and the worlds keep running and
# nothing closes. The running worlds end on the image they started with (10 minutes after their
# last player), the next ones start on the new one. The PROTOCOL_ID cannot have changed (it is
# in `crates/protocol`, one of the hub's), so the games join both.
#
# status.json also tells the kind of request (`update` or `rollback`), the PROTOCOL_ID of the
# checkout before and after the fetch (`from_protocol`, `to_protocol`), and when each step
# started and ended (`steps`: the last one has no end; the hub ends it at `finished_at`), for
# the history of deployments of the web admin.
#
# The worlds take the new image of the server at their next start.
#
#   rustcraft-update.sh                 does the update or the rollback asked for, if any
#   rustcraft-update.sh --hub-files TO  the hub's files that an update to the commit TO changes
#                                       (exit 1 if none: it would leave the hub and the worlds
#                                       running); rustcraft-autoupdate.sh asks it
#
# A rollback (`request/rollback`, asked from the web admin's Machine page) puts back the images
# the last update kept, with the same status.json:
#   rolling_back  the `:previous` images and the current ones trade places, and Compose restarts
#                 the hub and the agent on them
#   checking      the hub must answer /healthz within 2 minutes
# A failure trades them back. The database is left as it is: a migration of the newer version
# stays (README.md, "Updates from the game"). `built` and `previous` hold the commits of the
# current and the `:previous` images; a second rollback goes forward again.
#
# Environment (/etc/default/rustcraft-update): REPO (/srv/rustcraft-hub), BRANCH (main), REMOTE
# (origin), STATE (/var/lib/rustcraft-update), BACKUPS (/var/backups/rustcraft-hub), JOBS (2:
# the jobs of cargo; each rustc of the game takes up to 5 GB), HUB_URL (http://127.0.0.1:8080).
set -euo pipefail

repo=${REPO:-/srv/rustcraft-hub}
branch=${BRANCH:-main}
remote=${REMOTE:-origin}
state=${STATE:-/var/lib/rustcraft-update}
backups=${BACKUPS:-/var/backups/rustcraft-hub}
jobs=${JOBS:-2}
hub_url=${HUB_URL:-http://127.0.0.1:8080}

request=
log=$state/update.log
run=$state/run
compose=(docker compose -f "$repo/hub/compose.yaml")
build=(docker build --progress=plain --build-arg "CARGO_BUILD_JOBS=$jobs")
# image:current-tag, as Compose and realm-agent.toml name them
images=(rustcraft-server:hub rustcraft-hub:latest rustcraft-realm-agent:latest)

# What the images of the hub and of its agent are built from (hub/Dockerfile) and what Compose
# runs them with (compose.yaml and the files of its `configs`): an update that changes none of
# them leaves the hub running (see the header). Git pathspecs, as VPS_PATHS of
# rustcraft-autoupdate.sh; keep them in step with hub/Dockerfile. Not `hub/deploy` (nor
# `deploy/systemd`, where it moves): the updaters install themselves at the end of any update.
# The web admin is named at both its places (`hub/admin`, then `web/admin`), as VPS_PATHS names
# the moved paths.
HUB_PATHS=(
    rust-toolchain.toml Cargo.toml .cargo crates/protocol crates/habitants hub tools/perf-viewer
    web/admin
    ':(exclude)hub/deploy' ':(exclude)hub/tests' ':(exclude)hub/scripts' ':(exclude)hub/probe'
    ':(exclude)hub/secrets.example' ':(exclude)hub/realm-agent.example.toml'
    ':(exclude)hub/.gitignore' ':(exclude,glob)**/*.md' ':(exclude)tools/perf-viewer/serve.py'
)

# A JSON string of $1, without the control characters a log may hold.
json_string() {
    local s
    s=$(printf '%s' "$1" | sed 's/\x1b\[[0-9;]*[A-Za-z]//g' | tr -d '\000-\010\013-\037')
    s=${s//\\/\\\\}
    s=${s//\"/\\\"}
    s=${s//$'\t'/ }
    printf '"%s"' "$s"
}

# Writes status.json: $1 the state; the rest comes from the files of $run, which the heartbeat
# reads too. Written aside then moved, so that a reader never sees half of it.
write_status() {
    local field lines=() line
    local json="{\"state\":\"$1\""
    for field in id kind step started_at finished_at from to from_protocol to_protocol error; do
        [[ -s $run/$field ]] || continue
        # the error of the step under way is written ahead, in case it fails
        [[ $field == error && $1 != failed ]] && continue
        case $field in
            started_at | finished_at | from_protocol | to_protocol)
                json+=",\"$field\":$(<"$run/$field")" ;;
            *) json+=",\"$field\":$(json_string "$(<"$run/$field")")" ;;
        esac
    done
    [[ -f $run/reverted ]] && json+=',"reverted":true'
    # the steps, one line each in $run/steps: name, start, and end once the next one started
    local steps=() name started finished
    if [[ -s $run/steps ]]; then
        while read -r name started finished; do
            [[ $name =~ ^[a-z_]+$ && $started =~ ^[0-9]+$ ]] || continue
            if [[ $finished =~ ^[0-9]+$ ]]; then
                steps+=("{\"step\":\"$name\",\"started_at\":$started,\"finished_at\":$finished}")
            else
                steps+=("{\"step\":\"$name\",\"started_at\":$started}")
            fi
        done < "$run/steps"
    fi
    json+=",\"steps\":[$(IFS=,; printf '%s' "${steps[*]}")]"
    if [[ -s $log ]]; then
        while IFS= read -r line; do
            lines+=("$(json_string "$line")")
        done < <(tail -n 30 "$log")
    fi
    json+=",\"log\":[$(IFS=,; printf '%s' "${lines[*]}")]}"
    local part=$state/.status.json.$BASHPID
    printf '%s\n' "$json" > "$part"
    chmod 644 "$part"
    mv "$part" "$state/status.json"
}

step() {
    local now
    now=$(date +%s)
    # the step before ends as this one starts
    if [[ -s $run/steps ]]; then
        sed -i '$ s/^\([a-z_]* [0-9]*\)$/\1 '"$now"'/' "$run/steps"
    fi
    printf '%s %s\n' "$1" "$now" >> "$run/steps"
    echo "== $1" >> "$log"
    printf '%s' "$1" > "$run/step"
    write_status running
}

# Rewrites the status every 5 s, so that the log of a long build is seen as it grows.
heartbeat() {
    while sleep 5; do
        write_status running
    done
}

# Tags the images of $1 as $2 (`next`, `previous`, or `current`: the tags of $images).
retag() {
    local from=$1 to=$2 image name tag src dst
    for image in "${images[@]}"; do
        name=${image%%:*}
        tag=${image#*:}
        [[ $from == current ]] && src=$name:$tag || src=$name:$from
        [[ $to == current ]] && dst=$name:$tag || dst=$name:$to
        docker image inspect "$src" > /dev/null 2>&1 && docker tag "$src" "$dst"
    done
    return 0
}

untag_next() {
    local image
    for image in "${images[@]}"; do
        docker image rm "${image%%:*}:next" > /dev/null 2>&1 || true
    done
}

# Whether the hub answers within 2 minutes; asked often, as the server is closed meanwhile.
hub_answers() {
    local i
    for i in $(seq 240); do
        curl -fsS -m 2 "$hub_url/healthz" > /dev/null 2>&1 && return 0
        sleep 0.5
    done
    return 1
}

# The commit the images of the hub and of its agent were built from: the label of the hub's
# image, or `built` for an image made before it had one (the three images were then always
# built together). Nothing when neither tells.
hub_commit() {
    local commit
    commit=$(docker image inspect -f '{{index .Config.Labels "dev.rustcraft.hub-commit"}}' \
        "${images[1]}" 2> /dev/null || true)
    [[ $commit =~ ^[0-9a-f]{40}$ ]] || commit=$(cat "$state/built" 2> /dev/null || true)
    printf '%s' "$commit"
}

# The files of HUB_PATHS that the commit $1 changes since the hub's images; a line that says so
# when their commit is not known, as all would then be built again.
hub_files() {
    local from
    from=$(hub_commit)
    if [[ -z $from ]] || ! git -C "$repo" cat-file -e "$from^{commit}" 2> /dev/null; then
        echo "(the commit of the hub's images is not known)"
        return
    fi
    # apart, as HUB_PATHS leaves out Markdown: the build counts the files of `changes/` into the
    # PROTOCOL_ID that the hub announces (an exclusion of git applies to every path)
    git -C "$repo" diff --name-only "$from" "$1" -- "${HUB_PATHS[@]}" &&
        git -C "$repo" diff --name-only "$from" "$1" -- crates/protocol/changes
}

kind=update
from_commit=
switched=
dumped=
swapped=

# Before the last status, which the heartbeat must not overwrite.
stop_heartbeat() {
    if [[ -n ${heartbeat_pid:-} ]]; then
        kill "$heartbeat_pid" 2> /dev/null || true
        wait "$heartbeat_pid" 2> /dev/null || true
        heartbeat_pid=
    fi
}

on_exit() {
    local code=$?
    stop_heartbeat
    trap - EXIT
    if ((code == 0)); then
        return
    fi
    if [[ $kind == rollback ]]; then
        {
            echo "== the rollback failed (exit $code)"
            if [[ -n $swapped ]]; then
                echo "== trading the images back"
                swap_previous
                "${compose[@]}" up -d --no-build hub realm-agent
                hub_answers && echo "== the hub answers again" || echo "== the hub does not answer"
            fi
        } >> "$log" 2>&1 || true
    else
        {
            echo "== failed (exit $code), going back to $from_commit"
            if [[ -n $switched ]]; then
                : > "$run/reverted"
                retag previous current
                # the version before is gone: the `:previous` images are the current ones again
                rm -f "$state/previous"
                if [[ -n $dumped ]] && ! git -C "$repo" diff --quiet "$from_commit" HEAD -- hub/migrations; then
                    echo "== the update brought migrations: restoring the dump"
                    "${compose[@]}" stop hub
                    "${compose[@]}" exec -T db pg_restore -U hub -d hub --clean --if-exists < "$dumped"
                fi
                "${compose[@]}" up -d --no-build hub realm-agent
                hub_answers && echo "== the hub answers again" || echo "== the hub does not answer"
            fi
            if [[ -n $from_commit ]]; then
                git -C "$repo" reset --keep "$from_commit"
            fi
            untag_next
        } >> "$log" 2>&1 || true
    fi
    [[ -s $run/error ]] || echo "The $kind stopped at an unexpected error." > "$run/error"
    date +%s > "$run/finished_at"
    write_status failed
}

# The `:previous` images and the current ones trade places.
swap_previous() {
    local image name
    retag current swap
    retag previous current
    retag swap previous
    for image in "${images[@]}"; do
        name=${image%%:*}
        docker image rm "$name:swap" > /dev/null 2>&1 || true
    done
}

# The first 8 characters of the commit in the file $1, or nothing.
short_commit() {
    local commit
    commit=$(cat "$1" 2> /dev/null || true)
    printf '%s' "${commit:0:8}"
}

# Goes back to the images the last update kept (see the header).
rollback() {
    local image
    step rolling_back
    fail_with "No previous version of the hub was kept to go back to."
    for image in "${images[@]}"; do
        if ! docker image inspect "${image%%:*}:previous" > /dev/null 2>&1; then
            echo "== there is no ${image%%:*}:previous" >> "$log"
            return 1
        fi
    done
    short_commit "$state/built" > "$run/from"
    short_commit "$state/previous" > "$run/to"
    fail_with "Going back to the previous version failed."
    swapped=1
    swap_previous
    "${compose[@]}" up -d --no-build hub realm-agent >> "$log" 2>&1

    step checking
    fail_with "The previous hub did not answer."
    hub_answers

    # the commits trade places as the images did
    local built previous
    built=$(cat "$state/built" 2> /dev/null || true)
    previous=$(cat "$state/previous" 2> /dev/null || true)
    printf '%s\n' "$previous" > "$state/built"
    if [[ -n $built ]]; then
        printf '%s\n' "$built" > "$state/previous"
    else
        rm -f "$state/previous"
    fi
    rm -f "$run/error" "$run/step"
    date +%s > "$run/finished_at"
    echo "== done: the hub runs ${previous:0:8} again" >> "$log"
    stop_heartbeat
    write_status done
}

# The PROTOCOL_ID of the checkout, or nothing: the constant written in the crate, or else the
# one its build script counts from `crates/protocol/changes/` (the baseline
# `0001-baseline-<N>.md` plus one per other change, a change being a `.md` file other than the
# README).
protocol_id() {
    local id changes=$repo/crates/protocol/changes
    id=$(sed -n 's/^pub const PROTOCOL_ID: u64 = \([0-9]\{1,9\}\);.*$/\1/p' \
        "$repo/crates/protocol/src/lib.rs" 2> /dev/null || true)
    if [[ -z $id && -d $changes ]]; then
        local file name baseline= count=0
        for file in "$changes"/*.md; do
            [[ -f $file ]] || continue
            name=${file##*/}
            [[ $name == README.md ]] && continue
            count=$((count + 1))
            [[ $name =~ ^0001-baseline-([0-9]{1,9})\.md$ ]] && baseline=${BASH_REMATCH[1]}
        done
        [[ -n $baseline ]] && id=$((10#$baseline - 1 + count))
    fi
    printf '%s' "$id"
}

fail_with() {
    printf '%s' "$1" > "$run/error"
}

# The Dockerfile of the worlds' image in the checkout: `deploy/docker/Dockerfile`, or the root's
# in a tree from before it moved there.
server_dockerfile() {
    if [[ -f $repo/deploy/docker/Dockerfile ]]; then
        printf '%s' "$repo/deploy/docker/Dockerfile"
    else
        printf '%s' "$repo/Dockerfile"
    fi
}

# The image of the worlds, tagged `:next`, with the commit and the branch its telemetry tells (the
# image has no .git). The context is the root of the checkout, wherever the Dockerfile is.
build_server() {
    "${build[@]}" --build-arg "RUSTCRAFT_COMMIT=$(git -C "$repo" rev-parse --short=7 HEAD)" \
        --build-arg "RUSTCRAFT_BRANCH=$branch" \
        -f "$(server_dockerfile)" -t rustcraft-server:next "$repo" >> "$log" 2>&1
}

# The commit of the images now `:previous`, which a rollback puts back.
keep_previous_commit() {
    if [[ -s $state/built ]]; then
        cp "$state/built" "$state/previous"
    else
        rm -f "$state/previous"
    fi
}

# The end of an update: the commit of the current images, and the new updaters.
finish() {
    git -C "$repo" rev-parse HEAD > "$state/built"
    untag_next
    docker image prune -f >> "$log" 2>&1 || true
    # the updater of the new code, for the next update (a new file: this one keeps running),
    # and the automatic updates' script, where it is installed beside it. Their folder in the
    # checkout is `deploy/systemd`, or `hub/deploy` in a tree from before it moved there.
    local script new installed
    for script in rustcraft-update.sh rustcraft-autoupdate.sh; do
        new=$repo/deploy/systemd/$script
        [[ -f $new ]] || new=$repo/hub/deploy/$script
        installed=$(dirname "$0")/$script
        [[ $script == rustcraft-update.sh || -f $installed ]] || continue
        if [[ -f $new ]] && ! cmp -s "$new" "$installed"; then
            install -m 755 "$new" "$installed.new" && mv "$installed.new" "$installed"
            echo "== $script was updated" >> "$log"
        fi
    done
    rm -f "$run/error" "$run/step"
    date +%s > "$run/finished_at"
    echo "== done" >> "$log"
    stop_heartbeat
    write_status done
}

# An update that changes none of the hub's files (see the header): the worlds' image alone.
update_worlds_only() {
    echo "== none of the hub's files changed since $(hub_commit | cut -c1-8): the hub and the" \
        "worlds keep running, the next worlds start on the new image" >> "$log"
    step building
    fail_with "Building the server failed."
    build_server
    # the images before this update, which a rollback puts back: the hub's and the agent's are
    # the current ones, and stay
    retag current previous
    keep_previous_commit
    docker tag rustcraft-server:next "${images[0]}"
    finish
}

main() {
    if [[ ${1:-} == --hub-files ]]; then
        if [[ $# -ne 2 ]]; then
            echo "usage: $0 [--hub-files TO]" >&2
            return 2
        fi
        local files
        files=$(hub_files "$2")
        [[ -n $files ]] && printf '%s\n' "$files"
        [[ -n $files ]]
        return
    fi
    install -d -m 755 "$state"
    exec 9> "$state/lock"
    flock -n 9 || exit 0
    # an update first, should both be asked (the hub asks for one at a time)
    if [[ -f $state/request/update ]]; then
        kind=update
    elif [[ -f $state/request/rollback ]]; then
        kind=rollback
    else
        exit 0
    fi
    request=$state/request/$kind
    local id
    id=$(grep -o '"id":"[0-9a-f]\{16\}"' "$request" | cut -d'"' -f4 || true)
    local commit
    commit=$(grep -o '"commit":"[0-9a-f]\{40\}"' "$request" | cut -d'"' -f4 || true)
    rm -f "$request"
    if [[ -z $id ]]; then
        echo "rustcraft-update: a request without a valid id, ignored" >&2
        exit 0
    fi

    rm -rf "$run" && install -d -m 700 "$run"
    : > "$log" && chmod 600 "$log"
    printf '%s' "$id" > "$run/id"
    printf '%s' "$kind" > "$run/kind"
    date +%s > "$run/started_at"
    trap on_exit EXIT
    heartbeat &
    heartbeat_pid=$!

    if [[ $kind == rollback ]]; then
        rollback
        return
    fi

    step fetching
    fail_with "Fetching the latest code failed."
    from_commit=$(git -C "$repo" rev-parse HEAD)
    git -C "$repo" rev-parse --short=7 HEAD > "$run/from"
    protocol_id > "$run/from_protocol"
    git -C "$repo" fetch "$remote" "$branch" >> "$log" 2>&1
    if [[ -n $commit ]]; then
        echo "== to $commit, as asked" >> "$log"
        fail_with "The commit asked for is not one of $branch, or the checkout is past it."
        git -C "$repo" merge-base --is-ancestor "$commit" FETCH_HEAD
        git -C "$repo" merge --ff-only "$commit" >> "$log" 2>&1
        [[ $(git -C "$repo" rev-parse HEAD) == "$commit" ]]
        fail_with "Fetching the latest code failed."
    else
        git -C "$repo" merge --ff-only FETCH_HEAD >> "$log" 2>&1
    fi
    git -C "$repo" rev-parse --short=7 HEAD > "$run/to"
    protocol_id > "$run/to_protocol"
    local built
    built=$(cat "$state/built" 2> /dev/null || true)
    if [[ $built == "$(git -C "$repo" rev-parse HEAD)" ]]; then
        echo "== already up to date: the images are those of this commit" >> "$log"
        date +%s > "$run/finished_at"
        rm -f "$run/error" "$run/step"
        stop_heartbeat
        write_status done
        return
    fi

    # apart, so that a failure of git fails the update rather than reads as no change
    local hub_changes
    hub_changes=$(hub_files HEAD)
    if [[ -z $hub_changes ]]; then
        update_worlds_only
        return
    fi
    echo "== $(wc -l <<< "$hub_changes") of the hub's files changed: it restarts once built" >> "$log"

    # the hub and the worlds keep running meanwhile: the server closes only after the build
    step building
    fail_with "Building the server failed."
    build_server
    fail_with "Building the hub failed."
    # the commit the hub tells on the admin's Pulse; both targets share the builder stage, so
    # both get it, or the agent's build would build the hub again
    local hub_build=("${build[@]}" --build-arg "RUSTCRAFT_HUB_COMMIT=$(git -C "$repo" rev-parse HEAD)")
    "${hub_build[@]}" -f "$repo/hub/Dockerfile" --target hub -t rustcraft-hub:next "$repo" >> "$log" 2>&1
    "${hub_build[@]}" -f "$repo/hub/Dockerfile" --target realm-agent -t rustcraft-realm-agent:next \
        "$repo" >> "$log" 2>&1

    step saving_worlds
    fail_with "Stopping the worlds failed."
    # The hub starts no world from this step on, but one it began just before may still be
    # making its container: the pause lets it appear, and the second look stops one that
    # appeared while the first ones stopped.
    sleep 2
    local look worlds
    for look in 1 2; do
        worlds=$(docker ps --format '{{.Names}}' | grep -E '^rustcraft-realm-[0-9a-f-]{36}$' || true)
        [[ -n $worlds ]] || break
        echo "== stopping the worlds (look $look)" >> "$log"
        # their servers save on SIGTERM; 30 s as the agent gives them
        # shellcheck disable=SC2086
        docker stop -t 30 $worlds >> "$log" 2>&1
    done

    step restarting
    fail_with "Restarting the hub failed."
    # the dump a failure restores (`on_exit`), which takes seconds of the closed server: only
    # when the update brings migrations, which a failure must undo
    if ! git -C "$repo" diff --quiet "$from_commit" HEAD -- hub/migrations; then
        install -d -m 700 "$backups"
        dumped=$backups/hub-before-update.dump
        (umask 077 && "${compose[@]}" exec -T db pg_dump -U hub -Fc hub > "$dumped.part")
        mv "$dumped.part" "$dumped"
    fi
    switched=1
    retag current previous
    retag next current
    keep_previous_commit
    "${compose[@]}" up -d --no-build hub realm-agent >> "$log" 2>&1

    step checking
    fail_with "The new hub did not answer."
    hub_answers
    finish
}

main "$@"
