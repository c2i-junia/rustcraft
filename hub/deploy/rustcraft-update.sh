#!/bin/bash
# Updates the hub and its worlds to the latest code of the branch, when an admin asks for it
# from the game (`POST /v1/update`). The hub leaves `request/update` in the update folder, and
# `rustcraft-update.path` starts this script through `rustcraft-update.service`.
#
# The steps, written to `status.json` in the update folder as they go (the hub serves it as
# `GET /v1/update`, and Caddy does while the hub restarts):
#   fetching      git fetch, then a fast-forward of the checkout
#   saving_worlds the running worlds are stopped: their servers save as they stop, and the
#                 build needs the memory they hold. The hub starts none until the update ends.
#   building      the images of the worlds, the hub and the agent, tagged `:next`
#   restarting    a dump of the database, the `:next` images become the current ones (the
#                 current ones `:previous`), and Compose restarts the hub and the agent
#   checking      the hub must answer /healthz within 2 minutes
# A failure before `restarting` changes nothing but the checkout, which goes back. A failure
# after puts the `:previous` images back, restores the dump when the update brought new
# migrations, and restarts the hub on them. Either way the status is `failed`, with the step and
# the last lines of the log.
#
# The worlds take the new image of the server at their next start.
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

request=$state/request/update
log=$state/update.log
run=$state/run
compose=(docker compose -f "$repo/hub/compose.yaml")
# image:current-tag, as Compose and realm-agent.toml name them
images=(rustcraft-server:hub rustcraft-hub:latest rustcraft-realm-agent:latest)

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
    for field in id step started_at finished_at from to error; do
        [[ -s $run/$field ]] || continue
        # the error of the step under way is written ahead, in case it fails
        [[ $field == error && $1 != failed ]] && continue
        case $field in
            started_at | finished_at) json+=",\"$field\":$(<"$run/$field")" ;;
            *) json+=",\"$field\":$(json_string "$(<"$run/$field")")" ;;
        esac
    done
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

hub_answers() {
    local i
    for i in $(seq 60); do
        curl -fsS -m 2 "$hub_url/healthz" > /dev/null 2>&1 && return 0
        sleep 2
    done
    return 1
}

from_commit=
switched=
dumped=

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
    {
        echo "== failed (exit $code), going back to $from_commit"
        if [[ -n $switched ]]; then
            retag previous current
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
    [[ -s $run/error ]] || echo "The update stopped at an unexpected error." > "$run/error"
    date +%s > "$run/finished_at"
    write_status failed
}

fail_with() {
    printf '%s' "$1" > "$run/error"
}

main() {
    install -d -m 755 "$state"
    exec 9> "$state/lock"
    flock -n 9 || exit 0
    [[ -f $request ]] || exit 0
    local id
    id=$(grep -o '"id":"[0-9a-f]\{16\}"' "$request" | cut -d'"' -f4 || true)
    rm -f "$request"
    if [[ -z $id ]]; then
        echo "rustcraft-update: a request without a valid id, ignored" >&2
        exit 0
    fi

    rm -rf "$run" && install -d -m 700 "$run"
    : > "$log" && chmod 600 "$log"
    printf '%s' "$id" > "$run/id"
    date +%s > "$run/started_at"
    trap on_exit EXIT
    heartbeat &
    heartbeat_pid=$!

    step fetching
    fail_with "Fetching the latest code failed."
    from_commit=$(git -C "$repo" rev-parse HEAD)
    git -C "$repo" rev-parse --short=8 HEAD > "$run/from"
    git -C "$repo" fetch "$remote" "$branch" >> "$log" 2>&1
    git -C "$repo" merge --ff-only FETCH_HEAD >> "$log" 2>&1
    git -C "$repo" rev-parse --short=8 HEAD > "$run/to"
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

    step saving_worlds
    fail_with "Stopping the worlds failed."
    local worlds
    worlds=$(docker ps --format '{{.Names}}' | grep -E '^rustcraft-realm-[0-9a-f-]{36}$' || true)
    if [[ -n $worlds ]]; then
        # their servers save on SIGTERM; 30 s as the agent gives them
        # shellcheck disable=SC2086
        docker stop -t 30 $worlds >> "$log" 2>&1
    fi

    step building
    fail_with "Building the server failed."
    local build=(docker build --progress=plain --build-arg "CARGO_BUILD_JOBS=$jobs")
    "${build[@]}" -t rustcraft-server:next "$repo" >> "$log" 2>&1
    fail_with "Building the hub failed."
    # the commit the hub tells on the admin's Pulse; both targets share the builder stage, so
    # both get it, or the agent's build would build the hub again
    local hub_build=("${build[@]}" --build-arg "RUSTCRAFT_HUB_COMMIT=$(git -C "$repo" rev-parse HEAD)")
    "${hub_build[@]}" -f "$repo/hub/Dockerfile" --target hub -t rustcraft-hub:next "$repo" >> "$log" 2>&1
    "${hub_build[@]}" -f "$repo/hub/Dockerfile" --target realm-agent -t rustcraft-realm-agent:next \
        "$repo" >> "$log" 2>&1

    step restarting
    fail_with "Restarting the hub failed."
    install -d -m 700 "$backups"
    dumped=$backups/hub-before-update.dump
    (umask 077 && "${compose[@]}" exec -T db pg_dump -U hub -Fc hub > "$dumped.part")
    mv "$dumped.part" "$dumped"
    switched=1
    retag current previous
    retag next current
    "${compose[@]}" up -d --no-build hub realm-agent >> "$log" 2>&1

    step checking
    fail_with "The new hub did not answer."
    hub_answers

    git -C "$repo" rev-parse HEAD > "$state/built"
    untag_next
    docker image prune -f >> "$log" 2>&1 || true
    # the updater of the new code, for the next update (a new file: this one keeps running)
    local new=$repo/hub/deploy/rustcraft-update.sh
    if [[ -f $new ]] && ! cmp -s "$new" "$0"; then
        install -m 755 "$new" "$0.new" && mv "$0.new" "$0"
        echo "== the updater itself was updated" >> "$log"
    fi
    rm -f "$run/error" "$run/step"
    date +%s > "$run/finished_at"
    echo "== done" >> "$log"
    stop_heartbeat
    write_status done
}

main "$@"
