#!/usr/bin/env python3
"""Writes the Rustcraft Launcher's index.json to the release `nightly-builds`.
Run by .github/workflows/nightly.yml and launcher-index.yml:

    launcher_index.py [--repository OWNER/NAME] [--dry-run PATH]

The index lists the versions the launcher can install, newest first: each nightly kept in
`nightly-builds` (tools/dev/nightly_release.py) and each published stable release whose archives
are there. The protocol and the world format of a stable release are read from git at its tag.
The notes of a stable release are uploaded beside the nightlies' once, from its page.

The index is written again whole from what GitHub holds, so a run may follow another at any time.
GitHub is read without `gh`, with the token of GH_TOKEN when there is one; the uploads need `gh`
logged in. --dry-run writes the index to PATH and uploads nothing.
"""

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from datetime import UTC, datetime
from pathlib import Path

import nightly_release
from nightly_release import ARCHIVES, BUILDS, LAUNCHER, LAUNCHERS, SUMS

SCHEMA = 1
API = "https://api.github.com"
ROOT = Path(__file__).resolve().parents[2]
CHANGES = "crates/protocol/changes"
# Where the format of saved worlds was, newest first
WORLD_FORMAT = ["shared/src/world/meta.rs", "server/src/world/format.rs"]
STABLE = re.compile(r"v(\d+)\.(\d+)(?:\.(\d+))?")
NIGHTLY = re.compile(r"rustcraft-(.+-nightly\.\d{8})\.json")


class GitHub(nightly_release.GitHub):
    """Reads through GitHub's API and downloads, writes through `gh`."""

    def get(self, url, tries=3):
        headers = {"Accept": "application/vnd.github+json", "User-Agent": "rustcraft-index"}
        token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
        if token and url.startswith(API):
            headers["Authorization"] = f"Bearer {token}"
        request = urllib.request.Request(url, headers=headers)
        for left in reversed(range(tries)):
            try:
                with urllib.request.urlopen(request, timeout=60) as answer:
                    return answer.read()
            except urllib.error.HTTPError as error:
                if error.code < 500 or left == 0:
                    raise
            except urllib.error.URLError:
                if left == 0:
                    raise
            time.sleep(5)

    def releases(self):
        found, page = [], 1
        while True:
            url = f"{API}/repos/{self.repository}/releases?per_page=100&page={page}"
            releases = json.loads(self.get(url))
            found += releases
            if len(releases) < 100:
                return found
            page += 1

    def fetch(self, url):
        """The bytes of a file of a release, or None when it is gone."""
        try:
            return self.get(url)
        except urllib.error.HTTPError as error:
            if error.code == 404:
                return None
            raise


def protocol_of(names):
    """The protocol of a build whose crates/protocol/changes/ holds the files `names`, as
    crates/protocol/src/version.rs counts it: {"id", "hash"}, or None when it cannot be counted."""
    names = sorted((name for name in names if name != "README.md"), key=str.encode)
    if len(set(names)) != len(names) or not all(name.endswith(".md") for name in names):
        return None
    baselines = [re.fullmatch(r"0001-baseline-(\d+)\.md", name) for name in names]
    baselines = [int(found[1]) for found in baselines if found]
    if len(baselines) != 1 or baselines[0] == 0:
        return None
    # FNV-1a over the sorted names, each closed by a line feed
    hashed = 0xCBF2_9CE4_8422_2325
    for name in names:
        for byte in name.encode() + b"\n":
            hashed = ((hashed ^ byte) * 0x0000_0100_0000_01B3) & 0xFFFF_FFFF_FFFF_FFFF
    return {"id": baselines[0] - 1 + len(names), "hash": f"0x{hashed:016x}"}


def world_format_of(source):
    found = re.search(r"pub const FORMAT_VERSION: u32 = (\d+);", source)
    return int(found[1]) if found else None


def git(*args):
    command = ["git", *args]
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True).stdout


def facts_at(tag):
    """The commit, protocol and world format of a tag, read from git (the tag fetched when it is
    not here); None for what cannot be read."""
    try:
        known = ["git", "rev-parse", "-q", "--verify", f"refs/tags/{tag}"]
        if subprocess.run(known, cwd=ROOT, capture_output=True).returncode != 0:
            shallow = git("rev-parse", "--is-shallow-repository").strip() == "true"
            git("fetch", "--no-tags", *(["--depth=1"] if shallow else []), "origin", "tag", tag)
        commit = git("rev-parse", f"{tag}^{{commit}}").strip()
    except (OSError, subprocess.CalledProcessError) as error:
        print(f"{tag}: not in git: {error}", file=sys.stderr)
        return None, None, None
    try:
        names = git("ls-tree", "--name-only", f"{tag}:{CHANGES}").split()
        protocol = protocol_of(names)
    except subprocess.CalledProcessError:
        protocol = None
    world_format = None
    for path in WORLD_FORMAT:
        try:
            world_format = world_format_of(git("show", f"{tag}:{path}"))
        except subprocess.CalledProcessError:
            continue
        if world_format is not None:
            break
    return commit, protocol, world_format


def sha256_of(asset, sums):
    digest = asset.get("digest") or ""
    if digest.startswith("sha256:"):
        return digest.removeprefix("sha256:")
    return sums.get(asset["name"])


def files_of(assets, names, sums=None):
    """{system: {url, size, sha256}} for the files `names` ({system: name}), or None when one is
    missing or has no checksum."""
    files = {}
    for system, name in names.items():
        asset = assets.get(name)
        sha256 = asset and sha256_of(asset, sums or {})
        if not sha256:
            return None
        files[f"{system}-x86_64"] = {
            "url": asset["browser_download_url"],
            "size": asset["size"],
            "sha256": sha256,
        }
    return files


def fetched(github, asset):
    """The text of an asset, or None when there is none."""
    data = asset and github.fetch(asset["browser_download_url"])
    return data.decode() if data else None


def read_json(github, asset):
    text = fetched(github, asset)
    return json.loads(text) if text else None


def nightlies(github, repository, assets):
    for name, asset in assets.items():
        found = NIGHTLY.fullmatch(name)
        if not found:
            continue
        version = found[1]
        names = {system: f"rustcraft-{version}-{ending}" for system, ending in ARCHIVES.items()}
        files = files_of(assets, names)
        described = files and read_json(github, asset)
        if not described:
            print(f"{version}: incomplete, left out", file=sys.stderr)
            continue
        notes = assets.get(f"notes-{version}.md")
        yield {
            "version": version,
            "channel": described.get("channel", "nightly"),
            "commit": described.get("commit"),
            "built_at": described.get("built_at"),
            "protocol": described.get("protocol"),
            "world_format": described.get("world_format"),
            "notes_url": notes and notes["browser_download_url"],
            "page_url": f"https://github.com/{repository}/releases/tag/{nightly_release.TAG}",
            "files": files,
        }


def stables(github, repository, releases, facts):
    """The published stable releases that hold both archives, and the notes they lack in
    BUILDS, {name: text}."""
    entries, notes = [], {}
    for release in releases:
        tag = release["tag_name"]
        found = STABLE.fullmatch(tag)
        if release["draft"] or release["prerelease"] or not found:
            continue
        assets = {asset["name"]: asset for asset in release["assets"]}
        names = {system: f"rustcraft-{tag}-{ending}" for system, ending in ARCHIVES.items()}
        if not all(name in assets for name in names.values()):
            continue
        sums = {}
        if not all(sha256_of(assets[name], {}) for name in names.values()):
            lines = (fetched(github, assets.get(SUMS)) or "").splitlines()
            sums = {words[1]: words[0] for words in map(str.split, lines) if len(words) == 2}
        files = files_of(assets, names, sums)
        if not files:
            print(f"{tag}: no checksum of its archives, left out", file=sys.stderr)
            continue
        version = f"{found[1]}.{found[2]}.{found[3] or 0}"
        commit, protocol, world_format = facts(tag)
        notes_name = f"notes-{version}.md"
        if release.get("body"):
            notes[notes_name] = release["body"]
        notes_url = f"https://github.com/{repository}/releases/download/{BUILDS}/{notes_name}"
        entries.append({
            "version": version,
            "channel": "stable",
            "commit": commit,
            "built_at": release["published_at"],
            "protocol": protocol,
            "world_format": world_format,
            "notes_url": notes_url if release.get("body") else None,
            "page_url": release["html_url"],
            "files": files,
        })
    return entries, notes


def build_index(github, repository, facts=facts_at, upload=True):
    """The index of what GitHub holds now; with `upload`, the notes of the stable releases that
    BUILDS lacks are uploaded first."""
    releases = github.releases()
    builds = nightly_release.tagged(releases, BUILDS, draft=False)
    assets = {asset["name"]: asset for asset in builds[0]["assets"]} if builds else {}

    versions = list(nightlies(github, repository, assets))
    entries, notes = stables(github, repository, releases, facts)
    versions += entries
    missing = {name: text for name, text in notes.items() if name not in assets}
    if upload and missing:
        nightly_release.builds_release(github, None)
        with tempfile.TemporaryDirectory() as folder:
            files = [Path(folder, name) for name in sorted(missing)]
            for file in files:
                file.write_text(missing[file.name])
            github.upload(BUILDS, files)
    versions.sort(key=lambda entry: (entry["built_at"] or "", entry["version"]), reverse=True)

    launcher = None
    described = read_json(github, assets.get(f"{LAUNCHER}.json"))
    files = described and files_of(assets, LAUNCHERS)
    if files:
        launcher = {"version": described["version"], "files": files}
    return {
        "schema": SCHEMA,
        "generated_at": datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "repository": repository,
        "launcher": launcher,
        "versions": versions,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__.partition("\n")[0])
    default = os.environ.get("GITHUB_REPOSITORY", "rustcraft-dev/rustcraft")
    parser.add_argument("--repository", default=default, help="OWNER/NAME")
    parser.add_argument("--dry-run", metavar="PATH", help="write the index there, upload nothing")
    args = parser.parse_args()

    github = GitHub(args.repository)
    index = build_index(github, args.repository, upload=not args.dry_run)
    text = json.dumps(index, indent=2) + "\n"
    if args.dry_run:
        Path(args.dry_run).write_text(text)
    else:
        nightly_release.builds_release(github, None)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder, "index.json")
            path.write_text(text)
            nightly_release.retried(github.upload, BUILDS, [path])
    shown = ", ".join(entry["version"] for entry in index["versions"]) or "none"
    print(f"index.json: {shown}")


if __name__ == "__main__":
    main()
