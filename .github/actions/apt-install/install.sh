#!/bin/bash
# Installs the Ubuntu packages named as arguments, or fails. Two failures of the runners' mirror it
# goes through, both seen in December 2026:
#   - `apt-get update` succeeds without having read Ubuntu's lists at all ("Unable to locate
#     package mold" right after): the packages are missing, so the lists are read again;
#   - a mirror that sends a few kB/s: up to 27 minutes for what takes 3 seconds. The download has a
#     time limit; what it got is kept for the next try.
# The odd tries use the sources of the runner, the even ones Ubuntu's archive alone.
#
# For its test (install-selftest.sh): APT_SUDO, what runs apt-get as root (sudo; may be empty);
# APT_PAUSE, the seconds between tries; UPDATE_LIMIT and DOWNLOAD_LIMIT, in seconds.
set -euo pipefail

tries=4
update_limit=${UPDATE_LIMIT:-90}
download_limit=${DOWNLOAD_LIMIT:-180}
pause=${APT_PAUSE:-15}
read -r -a as_root <<< "${APT_SUDO-sudo}"

[ $# -gt 0 ] || { echo "usage: $0 <package>..." >&2; exit 2; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# apt reads the sources as its own user, `_apt`
chmod 755 "$work"
codename=$(. /etc/os-release && echo "${VERSION_CODENAME:-}")
for suite in "$codename" "$codename-updates" "$codename-security"; do
    echo "deb [signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg]" \
        "http://archive.ubuntu.com/ubuntu $suite main universe"
done > "$work/archive.list"

common=(-o Acquire::Retries=3 -o Acquire::http::Timeout=20 -o Acquire::https::Timeout=20
    -o DPkg::Lock::Timeout=60)

# apt-get stopped after $1 seconds. `timeout` runs as root too: it could not stop it otherwise.
limited() {
    local limit=$1
    shift
    "${as_root[@]}" timeout --kill-after=10 "$limit" apt-get "${common[@]}" "$@"
}

# The download of the packages and of what they need, with the options of apt given before `--`
download() {
    local options=()
    while [ "$1" != -- ]; do
        options+=("$1")
        shift
    done
    shift
    limited "$update_limit" "${options[@]}" -o APT::Update::Error-Mode=any update &&
        limited "$download_limit" "${options[@]}" install -y --download-only "$@"
}

for ((try = 1; try <= tries; try++)); do
    sources=()
    if ((try % 2 == 0)); then
        # the lists of the runner's sources stay, for the steps that install something after this
        sources=(-o "Dir::Etc::sourcelist=$work/archive.list" -o Dir::Etc::sourceparts=-
            -o APT::Get::List-Cleanup=0)
    fi
    if download "${sources[@]}" -- "$@"; then
        # No time limit here, nor another try: dpkg stopped halfway would leave a broken system
        "${as_root[@]}" apt-get "${common[@]}" "${sources[@]}" install -y "$@"
        exit 0
    fi
    if ((try < tries)); then
        echo "::warning::apt: try $try of $tries failed, next in $pause s"
        sleep "$pause"
    fi
done
echo "::error::The system packages could not be downloaded in $tries tries: $*"
exit 1
