#!/usr/bin/env python3
"""Builds the archive of the game for this system, Linux or Windows, in the current folder:

    python3 tools/dev/generate_release.py <name>

writes rustcraft-<name>-linux-x86_64.tar.gz or rustcraft-<name>-windows-x86_64.zip. <name> is the tag
of a release (v0.27) or the channel (nightly), whose archives keep one name. The game and the
server say the version of RUSTCRAFT_VERSION (as `cargo xtask version` prints it), else that of the
workspace; version.txt says it too. --no-compression leaves the folder instead of the archive.

An archive that lacks a file the game needs, or the built mod of a pack, is refused.
"""

import argparse
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import zipfile
from pathlib import Path

# What every archive holds, beside the mods of the packs and the two binaries
FILES = ["version.txt", "LICENSE.txt", "CHANGELOG.md", "ASSETS.md", "data/credits.txt"]
BINARIES = ["bin/rustcraft", "bin/rustcraft-server"]
# Where the packs of the repository go in an archive (`generate-release-folder` of the Justfile)
PACKS = {"assets/content": "data/content", "games": "data/network"}


def names_in(archive):
    """The paths of the files of an archive, from its root."""
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as opened:
            names = opened.namelist()
    else:
        with tarfile.open(archive) as opened:
            names = opened.getnames()
    return {name.removeprefix("./") for name in names}


def missing(names, repository, windows):
    """What an archive that holds `names` lacks to play every pack of `repository`."""
    suffix = ".exe" if windows else ""
    wanted = FILES + [binary + suffix for binary in BINARIES]
    lacking = [name for name in wanted if name not in names]
    for source, packed in PACKS.items():
        for manifest in sorted(repository.glob(f"{source}/*/mod/Cargo.toml")):
            pack = f"{packed}/{manifest.parent.parent.name}"
            built = (n for n in names if n.endswith(".wasm") and n.rpartition("/")[0] == pack)
            if not any(built):
                lacking.append(f"{pack}/*.wasm")
    return lacking


def main():
    parser = argparse.ArgumentParser(description=__doc__.partition("\n")[0])
    parser.add_argument("name", help="what the archive is named after: v0.27, nightly")
    parser.add_argument("--no-compression", action="store_true", help="leave the folder")
    args = parser.parse_args()

    system = platform.system().lower()
    if system not in ("linux", "windows"):
        sys.exit("Only Linux and Windows have an archive")
    folder = Path(f"rustcraft-{args.name}-{system}-x86_64")
    if Path("release").exists() or folder.exists():
        sys.exit(f"release/ or {folder}/ is left from another build: remove it first")

    # the commit built, which is not always the one GitHub names in GITHUB_SHA
    env = dict(os.environ)
    if not env.get("RUSTCRAFT_COMMIT"):
        head = ["git", "rev-parse", "--short=7", "HEAD"]
        env["RUSTCRAFT_COMMIT"] = subprocess.check_output(head, text=True).strip()
    subprocess.run(["just", "generate-release-folder"], check=True, env=env)
    version = env.get("RUSTCRAFT_VERSION") or args.name
    Path("release", "version.txt").write_text(version)
    shutil.move("release", folder)
    if args.no_compression:
        print(f"{folder}/: {version}")
        return

    kind = "gztar" if system == "linux" else "zip"
    archive = Path(shutil.make_archive(str(folder), kind, root_dir=folder))
    lacking = missing(names_in(archive), Path("."), system == "windows")
    if lacking:
        archive.unlink()
        sys.exit(f"{archive.name} lacks {', '.join(lacking)}")
    print(f"{archive.name}: {version}")


if __name__ == "__main__":
    main()
