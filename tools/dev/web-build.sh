#!/usr/bin/env bash
# Builds the game for a browser page into a site folder, ready to be served under any path
# (`/play/`): its links are relative (web/play/README.md).
#
#   tools/dev/web-build.sh [--release | --dist] [--out DIR]   build into DIR (target/web-site)
#   tools/dev/web-build.sh --check [--quiet]         cargo check of the page's crates for wasm32
#
# The build: `crates/web` for wasm32-unknown-unknown (the `play` profile, `--release` for a
# release), bound to the page by the wasm-bindgen CLI, which must be the version of the
# wasm-bindgen crate in Cargo.lock; the asset pack of assets/ (tools/dev/web-pack.py);
# web/play/index.html with the names and sizes of those files, and its pictures. The module and
# the pack are named after a hash of their bytes, so that a browser may keep them for good;
# index.html names them.
#
# --dist is the build of rustcraft.dev/play, which the CI makes (.github/workflows/web.yml): the
# `web-release` profile (Cargo.toml), the module optimized again by wasm-opt (binaryen), and a
# brotli and a gzip copy of the module, its glue and the pack, which Caddy serves to the
# browsers that take them (web/play/README.md, "Deploy"). It takes long: brotli -q 11 alone is
# minutes.
set -euo pipefail
cd "$(dirname "$0")/../.."

profile=play
site=target/web-site
check=0
dist=0
quiet=()
while [ $# -gt 0 ]; do
    case "$1" in
        --release) profile=release ;;
        --dist) profile=web-release; dist=1 ;;
        --out) site="$2"; shift ;;
        --check) check=1 ;;
        --quiet) quiet=(--quiet) ;;
        *) sed -n '2,6p' "$0" >&2; exit 2 ;;
    esac
    shift
done

# The features of the page's crates alone: those the server adds to the workspace's (wasmtime,
# sockets...) do not build for a browser
export CARGO_RESOLVER_FEATURE_UNIFICATION=selected
# getrandom 0.3 takes the page's randomness only with this cfg (the 0.2 and 0.4 of the client's
# Cargo.toml with their features)
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS='--cfg getrandom_backend="wasm_js"'
cargo_args=(-p rustcraft-web --target wasm32-unknown-unknown --profile "$profile")

if [ "$check" = 1 ]; then
    exec tools/dev/cargo.sh check "${quiet[@]}" "${cargo_args[@]}"
fi

wanted="$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/"/, "", $3); print $3 }' Cargo.lock)"
found="$(wasm-bindgen --version 2>/dev/null | awk '{ print $2 }' || true)"
if [ "$found" != "$wanted" ]; then
    echo "web-build: wasm-bindgen ${found:-is missing}, ${wanted} wanted:" >&2
    echo "  cargo install wasm-bindgen-cli --version ${wanted} --locked" >&2
    exit 1
fi
if [ "$dist" = 1 ]; then
    for tool in wasm-opt brotli gzip; do
        command -v "$tool" > /dev/null || { echo "web-build: --dist needs $tool" >&2; exit 1; }
    done
fi

# The commit the page shows and reports (`client::set_build`)
export RUSTCRAFT_COMMIT="${RUSTCRAFT_COMMIT:-$(git rev-parse --short=7 HEAD 2>/dev/null || echo unknown)}"
export RUSTCRAFT_BRANCH="${RUSTCRAFT_BRANCH:-$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)}"
if [ -z "${RUSTCRAFT_DIRTY:-}" ]; then
    RUSTCRAFT_DIRTY=0
    git diff --quiet HEAD 2>/dev/null || RUSTCRAFT_DIRTY=1
    export RUSTCRAFT_DIRTY
fi

tools/dev/cargo.sh build "${cargo_args[@]}"

staging="$site.new"
rm -rf "$staging"
mkdir -p "$staging"
wasm-bindgen --target web --no-typescript --out-name rustcraft --out-dir "$staging" \
    "target/wasm32-unknown-unknown/$profile/rustcraft-web.wasm"
if [ "$dist" = 1 ]; then
    # Measured on 2026-12-10 in Chrome: -O2 takes the module from 90 to 85 MB and its frames in the
    # menu from 3.9 to 3.7 ms, for 0.2 MB more once compressed (12.2 MB with brotli). -Os made it
    # 82 MB, with the same frames in the menu and the same 12.2 MB; -O2 for the loops of the
    # world, which the menu does not run. The features are those rustc builds
    # wasm32-unknown-unknown with (its `generic` CPU), named: the module, stripped, no longer says
    # them, and wasm-opt must use none that rustc did not.
    wasm-opt --mvp-features --enable-bulk-memory --enable-bulk-memory-opt \
        --enable-call-indirect-overlong --enable-multivalue --enable-mutable-globals \
        --enable-nontrapping-float-to-int --enable-reference-types --enable-sign-ext \
        -O2 "$staging/rustcraft_bg.wasm" -o "$staging/rustcraft_bg.opt.wasm"
    mv "$staging/rustcraft_bg.opt.wasm" "$staging/rustcraft_bg.wasm"
fi
hash="$(cat "$staging/rustcraft_bg.wasm" "$staging/rustcraft.js" | sha256sum | cut -c1-16)"
js="rustcraft-$hash.js"
wasm="rustcraft-$hash.wasm"
mv "$staging/rustcraft.js" "$staging/$js"
mv "$staging/rustcraft_bg.wasm" "$staging/$wasm"

pack="$(python3 tools/dev/web-pack.py assets "$staging")"

cp assets/icons/hicolor/scalable/apps/rustcraft.svg "$staging/favicon.svg"
cp assets/icons/hicolor/32x32/apps/rustcraft.png "$staging/favicon.png"
cp assets/graphics/title.png assets/graphics/background.png "$staging/"

python3 - "$staging" "$js" "$wasm" "$pack" "$RUSTCRAFT_COMMIT" <<'EOF'
import json, os, sys
site, js, wasm, pack, commit = sys.argv[1:]
build = {
    "js": js,
    "wasm": wasm,
    "wasmSize": os.path.getsize(os.path.join(site, wasm)),
    "pack": pack,
    "packSize": os.path.getsize(os.path.join(site, pack)),
    "commit": commit,
}
page = open("web/play/index.html").read()
marker = "const rustcraftBuild = null;"
assert page.count(marker) == 1, "web/play/index.html: the build's marker is missing"
page = page.replace(marker, f"const rustcraftBuild = {json.dumps(build)};")
open(os.path.join(site, "index.html"), "w").write(page)
EOF

# The copies Caddy serves (`precompressed br gzip`), side by side: brotli -q 11 takes one core for
# minutes on the module
if [ "$dist" = 1 ]; then
    pids=()
    for file in "$js" "$wasm" "$pack"; do
        brotli -q 11 -k -f "$staging/$file" & pids+=($!)
        gzip -9 -k -f "$staging/$file" & pids+=($!)
    done
    for pid in "${pids[@]}"; do
        wait "$pid"
    done
fi

rm -rf "$site"
mv "$staging" "$site"
echo "web-build: $site ($profile, $RUSTCRAFT_COMMIT)"
ls -l "$site"
