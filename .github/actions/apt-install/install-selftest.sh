#!/bin/bash
# Tests install.sh with a fake apt-get: nothing is installed.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Fails its first $FAIL_DOWNLOADS downloads, as when the lists lack the packages
cat > "$work/apt-get" << 'EOF'
#!/bin/bash
echo "$*" >> "$CALLS"
if [[ $* == *--download-only* ]]; then
    sleep "${SLOW:-0}"
    (($(grep -c -- --download-only "$CALLS") > FAIL_DOWNLOADS)) || exit 100
elif [[ $* == *install* ]]; then
    exit "${INSTALL_CODE:-0}"
fi
EOF
chmod +x "$work/apt-get"

# $1 the name, $2 the exit code wanted, $3 the downloads wanted, $4 the installs wanted
check() {
    local code=0 downloads installs
    : > "$work/calls"
    CALLS=$work/calls PATH=$work:$PATH APT_SUDO= APT_PAUSE=0 \
        "$here/install.sh" mold clang > "$work/out" 2>&1 || code=$?
    downloads=$(grep -c -- --download-only "$work/calls" || true)
    installs=$(grep -v -- --download-only "$work/calls" | grep -c 'install -y mold clang$' || true)
    if [ "$code $downloads $installs" != "$2 $3 $4" ]; then
        echo "FAILED $1: exit, downloads, installs: $code $downloads $installs, not $2 $3 $4"
        cat "$work/out" "$work/calls"
        exit 1
    fi
    echo "ok $1"
}

FAIL_DOWNLOADS=0 check "the first try is enough" 0 1 1
FAIL_DOWNLOADS=1 check "the second try uses the archive" 0 2 1
[ "$(grep -c 'sourceparts=-.*install' "$work/calls")" = 2 ] || { echo "FAILED: not from the archive"; exit 1; }
FAIL_DOWNLOADS=99 check "no try works: a failure, nothing installed" 1 4 0
FAIL_DOWNLOADS=0 INSTALL_CODE=100 check "a failed install is a failure" 100 1 1
SLOW=30 DOWNLOAD_LIMIT=1 FAIL_DOWNLOADS=0 check "a download that crawls is stopped" 1 4 0
