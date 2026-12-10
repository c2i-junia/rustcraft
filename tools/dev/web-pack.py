#!/usr/bin/env python3
"""Packs the data files a browser build of the client reads into one asset pack.

    tools/dev/web-pack.py [--list] [--with-mods] ASSETS_DIR OUT_DIR

Writes OUT_DIR/assets-<hash>.pack, named after a hash of its bytes so that a browser may keep it
for good, and prints its name. The page fetches it whole before the game starts
(web/play/README.md); `shared::web_files::pack` reads it, and documents the format:

    magic  b"RCPACK01"
    count  u32 LE
    index  count x (path length u16 LE, path UTF-8 under assets/ joined by "/", size u32 LE)
    data   the files' bytes, one after the other, in the order of the index

The files are those of ASSETS_DIR (`assets/`, the game's assets folder) that git tracks, or
would (untracked but not ignored), less those the client never reads in a page:

- the sources and builds of the mods (any `mod/` or `target/` folder), which servers run;
- `network/`, the packs of the official network's games in an installed assets folder (`games/`
  in the source tree, beside `assets/`, so never packed from it): their mods run on its servers,
  and the client reads them only for the bench, which a page has not;
- `icons/` and `credits.txt`, which the client's binary embeds;
- Rust files, Cargo's manifests and locks, built mods (`*.wasm`) and hidden files. A pack's
  manifest, `pack.toml`, goes in.

Without git, every file of ASSETS_DIR less those. With --list, prints each packed file and its
size.

With --with-mods, the pack also holds the built mods of the packs of `content/`
(`content/<pack>/*.wasm`, which `just build-mods` writes and git ignores), for a build with a
server of its own: the Android app (`tools/dev/android.sh`), whose solo worlds run them.
"""

import hashlib
import os
import struct
import subprocess
import sys
from pathlib import Path, PurePosixPath

MAGIC = b"RCPACK01"
SKIPPED_FOLDERS = {"mod", "target"}
SKIPPED_TOP = {"network", "icons", "credits.txt"}
SKIPPED_NAMES = {"Cargo.toml", "Cargo.lock"}
SKIPPED_SUFFIXES = {".rs", ".wasm"}


def candidates(assets: Path) -> list[str]:
    """The paths under `assets` of its files, as git lists them, else as the folder holds them."""
    try:
        listed = subprocess.run(
            ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "."],
            cwd=assets,
            capture_output=True,
            check=True,
        ).stdout
        paths = [p.decode() for p in listed.split(b"\0") if p]
    except (OSError, subprocess.CalledProcessError):
        paths = [
            str(PurePosixPath(*(Path(root) / name).relative_to(assets).parts))
            for root, _, names in os.walk(assets)
            for name in names
        ]
    # a file deleted but still in git's index is gone
    return sorted(p for p in set(paths) if (assets / p).is_file())


def packed(path: str) -> bool:
    parts = PurePosixPath(path).parts
    if parts[0] in SKIPPED_TOP:
        return False
    if any(part in SKIPPED_FOLDERS or part.startswith(".") for part in parts):
        return False
    if parts[-1] in SKIPPED_NAMES:
        return False
    return PurePosixPath(path).suffix not in SKIPPED_SUFFIXES


def built_mods(assets: Path) -> list[str]:
    """The paths under `assets` of the mods built for its packs of `content/`."""
    return sorted(
        str(PurePosixPath(*p.relative_to(assets).parts)) for p in assets.glob("content/*/*.wasm")
    )


def encode(files: list[tuple[str, bytes]]) -> bytes:
    index = [MAGIC, struct.pack("<I", len(files))]
    for path, content in files:
        name = path.encode()
        index.append(struct.pack("<H", len(name)) + name + struct.pack("<I", len(content)))
    return b"".join(index + [content for _, content in files])


def main() -> None:
    args = sys.argv[1:]
    listing = "--list" in args
    with_mods = "--with-mods" in args
    args = [a for a in args if a not in ("--list", "--with-mods")]
    if len(args) != 2:
        sys.exit(__doc__)
    assets, out = Path(args[0]), Path(args[1])
    paths = [p for p in candidates(assets) if packed(p)]
    if with_mods:
        paths = sorted(set(paths) | set(built_mods(assets)))
    files = [(p, (assets / p).read_bytes()) for p in paths]
    if not files:
        sys.exit(f"web-pack: no asset file in {assets}")
    pack = encode(files)
    name = f"assets-{hashlib.sha256(pack).hexdigest()[:16]}.pack"
    out.mkdir(parents=True, exist_ok=True)
    (out / name).write_bytes(pack)
    if listing:
        for path, content in files:
            print(f"{len(content):>10}  {path}", file=sys.stderr)
    print(
        f"web-pack: {len(files)} files, {len(pack) / 1e6:.1f} MB in {out / name}",
        file=sys.stderr,
    )
    print(name)


if __name__ == "__main__":
    main()
