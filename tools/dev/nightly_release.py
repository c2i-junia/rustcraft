#!/usr/bin/env python3
"""Publishes the nightly: the GitHub pre-release `nightly`, its tag, and the server image `:nightly`.
Run by .github/workflows/nightly.yml, with `gh` and `docker` logged in:

    nightly_release.py publish --version V --commit SHA --notes FILE --dist DIR
        [--protocol-id N --protocol-hash 0xHEX] [--world-format N] [--launcher-version V]
    nightly_release.py rollback

The archives keep their names from one night to the next, so a nightly replaces the one before. It
is never replaced file by file: the new one is uploaded whole to a draft, which nobody sees, and
checked; then the two are swapped, the old one becoming the draft `nightly-previous`. If the swap
fails, the old one is put back. `rollback` swaps the nightly with `nightly-previous` again.

Once published, the nightly is also kept under its own version in the release `nightly-builds`,
which the launcher downloads from (tools/dev/launcher_index.py): its archives, notes and a JSON
that describes it, for KEEP_DAYS days, and the launcher's binaries, replaced each night. `dist`
holds the launcher's binaries beside the archives when they were built.
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from pathlib import Path

TAG = "nightly"
# The names the drafts go by: a draft makes no tag
NEXT = "nightly-next"
PREVIOUS = "nightly-previous"
SUMS = "SHA256SUMS.txt"

# The release the launcher reads, and how long it keeps a nightly
BUILDS = "nightly-builds"
KEEP_DAYS = 14
BUILDS_TITLE = "Builds for the launcher"
BUILDS_NOTES = (
    "Not a version of the game to download by hand: the files the Rustcraft Launcher reads. "
    "`index.json` lists the versions it can install; each nightly is kept here under its own "
    f"version, and removed {KEEP_DAYS} days after a newer one. To play, take the latest release "
    "or the launcher.\n"
)
# The end of the name of an archive, after `rustcraft-<name>-`, per system
ARCHIVES = {"linux": "linux-x86_64.tar.gz", "windows": "windows-x86_64.zip"}
LAUNCHER = "rustcraft-launcher"
LAUNCHERS = {"linux": f"{LAUNCHER}-linux-x86_64", "windows": f"{LAUNCHER}-windows-x86_64.exe"}


class GitHub:
    """The calls this script makes, through `gh`."""

    def __init__(self, repository):
        self.repository = repository

    def api(self, method, path, body=None):
        command = ["gh", "api", "--method", method, f"repos/{self.repository}/{path}"]
        if body is not None:
            command += ["--input", "-"]
        sent = None if body is None else json.dumps(body)
        out = subprocess.run(command, input=sent, text=True, check=True, stdout=subprocess.PIPE)
        return json.loads(out.stdout) if out.stdout.strip() else None

    def releases(self):
        path = f"repos/{self.repository}/releases?per_page=100"
        command = ["gh", "api", "--paginate", "--slurp", path]
        pages = json.loads(subprocess.check_output(command, text=True))
        return [release for page in pages for release in page]

    def edit_release(self, release, **fields):
        return self.api("PATCH", f"releases/{release['id']}", fields)

    def delete_release(self, release):
        self.api("DELETE", f"releases/{release['id']}")

    def draft(self, tag, commit, title, notes, files):
        command = ["gh", "release", "create", tag, "--repo", self.repository, "--draft"]
        command += ["--prerelease", "--target", commit, "--title", title, "--notes-file", "-"]
        subprocess.run([*command, *map(str, files)], input=notes, text=True, check=True)

    def create_release(self, tag, commit, title, notes):
        """A published pre-release, never `latest`; at the default branch without `commit`."""
        command = ["gh", "release", "create", tag, "--repo", self.repository, "--prerelease"]
        command += ["--latest=false", "--title", title, "--notes-file", "-"]
        if commit:
            command += ["--target", commit]
        subprocess.run(command, input=notes, text=True, check=True)

    def upload(self, tag, files):
        """Uploads `files` to the release of `tag`, in place of those of the same name."""
        command = ["gh", "release", "upload", tag, "--repo", self.repository, "--clobber"]
        subprocess.run([*command, *map(str, files)], check=True)

    def delete_asset(self, asset):
        self.api("DELETE", f"releases/assets/{asset['id']}")

    def tag_commit(self, tag):
        """The commit of a tag, or None."""
        refs = self.api("GET", f"git/matching-refs/tags/{tag}")
        found = [ref for ref in refs if ref["ref"] == f"refs/tags/{tag}"]
        return found[0]["object"]["sha"] if found else None

    def move_tag(self, tag, commit):
        if self.tag_commit(tag) is None:
            self.api("POST", "git/refs", {"ref": f"refs/tags/{tag}", "sha": commit})
        else:
            self.api("PATCH", f"git/refs/tags/{tag}", {"sha": commit, "force": True})

    def move_image(self, commit):
        image = f"ghcr.io/{self.repository}/rustcraft-server".lower()
        source = f"{image}:dev-{commit[:7]}"
        command = ["docker", "buildx", "imagetools", "create", "--tag", f"{image}:{TAG}", source]
        subprocess.run(command, check=True)


def retried(call, *args, pause=5, **kwargs):
    """`call`, tried three times: GitHub fails now and then."""
    for left in (2, 1, 0):
        try:
            return call(*args, **kwargs)
        except subprocess.CalledProcessError as error:
            if left == 0:
                raise
            print(f"tried again in {pause} s: {error}", file=sys.stderr)
            time.sleep(pause)


def tagged(releases, tag, draft):
    return [r for r in releases if r["tag_name"] == tag and r["draft"] == draft]


def show(github, release, commit, pause):
    """Publishes a draft as the nightly. `latest` stays the last stable release."""
    fields = {"tag_name": TAG, "target_commitish": commit, "draft": False}
    fields |= {"prerelease": True, "make_latest": "false"}
    shown = retried(github.edit_release, release, pause=pause, **fields)
    if shown["draft"] or shown["tag_name"] != TAG:
        raise RuntimeError("GitHub did not publish the release")


def swap(github, new, commit, pause):
    """Puts the draft `new` in the place of the nightly, or leaves the nightly as it was."""
    shown = tagged(github.releases(), TAG, draft=False)
    old = shown[0] if shown else None
    old_commit = github.tag_commit(TAG)
    try:
        retried(github.move_tag, TAG, commit, pause=pause)
        if old:
            hidden = retried(github.edit_release, old, pause=pause, draft=True, tag_name=PREVIOUS)
            if not hidden["draft"]:
                raise RuntimeError("GitHub did not turn the old nightly into a draft")
        show(github, new, commit, pause)
    except Exception:
        # the old one again, whatever was done: each of these may be done twice
        print("the swap failed: putting the nightly back as it was", file=sys.stderr)
        if old_commit:
            retried(github.move_tag, TAG, old_commit, pause=pause)
        if old:
            # an answer lost on the way may have published the new one: one release per tag
            name = new["tag_name"]
            retried(github.edit_release, new, pause=pause, draft=True, tag_name=name)
            show(github, old, old_commit or old["target_commitish"], pause)
        raise
    return old


def sha256(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def holds(release, files):
    """Whether the files of a release are `files`, byte for byte."""
    uploaded = {asset["name"]: asset["digest"] for asset in release["assets"]}
    return uploaded == {file.name: f"sha256:{sha256(file)}" for file in files}


@dataclass
class Build:
    """What the launcher is told of a nightly, beside its archives."""

    # the fragments of the changelog, without the introduction of the nightly's page
    notes: str
    # {"id": 166, "hash": "0x1b9bec6e9ab5d655"}, or None
    protocol: dict | None = None
    world_format: int | None = None
    # None: the launcher's binaries are not kept
    launcher_version: str | None = None


def builds_release(github, commit):
    """The release BUILDS, made when missing."""
    found = tagged(github.releases(), BUILDS, draft=False)
    if not found:
        github.create_release(BUILDS, commit, BUILDS_TITLE, BUILDS_NOTES)
        found = tagged(github.releases(), BUILDS, draft=False)
    return found[0]


def nightly_day(name):
    """The day of the nightly a dated file of BUILDS belongs to, or None for another file."""
    pattern = r"(?:rustcraft|notes)-\d+\.\d+\.\d+-nightly\.(\d{8})(?:-.+|\.json|\.md)"
    found = re.fullmatch(pattern, name)
    return datetime.strptime(found[1], "%Y%m%d").date() if found else None


def keep_build(github, version, commit, archives, dist, build, pause):
    """Keeps the nightly under its version in BUILDS, and the launcher, then drops the nightlies
    older than KEEP_DAYS. Each file is uploaded once: a run again uploads what is missing."""
    release = builds_release(github, commit)
    uploaded = {asset["name"]: asset.get("digest") for asset in release["assets"]}

    def send(*files):
        new = [f for f in files if uploaded.get(f.name) != f"sha256:{sha256(f)}"]
        if new:
            retried(github.upload, BUILDS, new, pause=pause)

    with tempfile.TemporaryDirectory(dir=dist) as folder:
        dated = []
        for system, ending in ARCHIVES.items():
            (archive,) = [a for a in archives if f"-{system}-" in a.name]
            dated.append(Path(folder, f"rustcraft-{version}-{ending}"))
            os.link(archive, dated[-1])
        notes = Path(folder, f"notes-{version}.md")
        notes.write_text(build.notes)
        described = Path(folder, f"rustcraft-{version}.json")
        built_at = datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
        fields = {"version": version, "channel": "nightly", "commit": commit, "built_at": built_at}
        fields |= {"protocol": build.protocol, "world_format": build.world_format}
        described.write_text(json.dumps(fields, indent=2) + "\n")
        # the JSON last: the index lists a version once it is there
        send(*dated, notes)
        send(described)

        binaries = [Path(dist, name) for name in LAUNCHERS.values()]
        if build.launcher_version and all(binary.exists() for binary in binaries):
            launcher = Path(folder, f"{LAUNCHER}.json")
            launcher.write_text(json.dumps({"version": build.launcher_version}) + "\n")
            send(*binaries)
            send(launcher)
        else:
            print("no launcher to keep: its version or a binary is missing", file=sys.stderr)

    release = tagged(github.releases(), BUILDS, draft=False)[0]
    days = {asset["name"]: nightly_day(asset["name"]) for asset in release["assets"]}
    newest = max(filter(None, days.values()), default=None)
    if newest is None:
        return
    oldest = newest - timedelta(days=KEEP_DAYS)
    stale = [asset for asset in release["assets"] if (days[asset["name"]] or oldest) < oldest]
    # the JSON first, so that the index never lists a version whose archives are going
    for asset in sorted(stale, key=lambda a: not a["name"].endswith(".json")):
        github.delete_asset(asset)


def publish(github, version, commit, notes, dist, pause=5, build=None):
    """Publishes the nightly, then keeps it in BUILDS when `build` says what it is."""
    found = sorted(Path(dist).glob("rustcraft-*"))
    archives = [file for file in found if not file.name.startswith(f"{LAUNCHER}-")]
    systems = {name for name in ("linux", "windows") if any(name in a.name for a in archives)}
    if len(archives) != 2 or len(systems) != 2:
        raise RuntimeError(f"expected a Linux and a Windows archive: {[a.name for a in archives]}")
    sums = Path(dist, SUMS)
    sums.write_text("".join(f"{sha256(a)}  {a.name}\n" for a in archives))
    files = [*archives, sums]

    shown = tagged(github.releases(), TAG, draft=False)
    if shown and holds(shown[0], files):
        # this job run again after the image or BUILDS failed: the nightly before stays the
        # previous one
        github.move_image(commit)
        if build:
            keep_build(github, version, commit, archives, dist, build, pause)
        return

    # what a run stopped on its way left
    for left in tagged(github.releases(), NEXT, draft=True):
        github.delete_release(left)
    github.draft(NEXT, commit, f"Nightly {version}", notes, files)
    new = tagged(github.releases(), NEXT, draft=True)[0]
    if not holds(new, files):
        raise RuntimeError("the draft does not hold the files built")

    old = swap(github, new, commit, pause)
    # one nightly is kept to go back to
    if old:
        for older in tagged(github.releases(), PREVIOUS, draft=True):
            if older["id"] != old["id"]:
                github.delete_release(older)
    github.move_image(commit)
    if build:
        keep_build(github, version, commit, archives, dist, build, pause)


def rollback(github, pause=5):
    """Back to the nightly before; the one left takes its place as the previous one."""
    kept = tagged(github.releases(), PREVIOUS, draft=True)
    if not kept:
        raise RuntimeError("no previous nightly is kept")
    previous = max(kept, key=lambda release: release["created_at"])
    commit = previous["target_commitish"]
    swap(github, previous, commit, pause)
    github.move_image(commit)
    return commit


def introduction(repository, version, commit):
    """What the page of the nightly says before its changes."""
    url = f"https://github.com/{repository}"
    return (
        f"**{version}**, built from [`{commit[:7]}`]({url}/commit/{commit}): the game as it is on "
        "`main`, before the next version. It may break: keep a copy of the worlds you care for, and "
        f"take the [latest release]({url}/releases/latest) for a stable game. A game and a server "
        "need the same network protocol to play together.\n\n"
        f"Server image: `ghcr.io/{repository}/rustcraft-server:nightly`\n\n"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.partition("\n")[0])
    tasks = parser.add_subparsers(dest="task", required=True)
    publishing = tasks.add_parser("publish")
    for option in ("version", "commit", "notes", "dist"):
        publishing.add_argument(f"--{option}", required=True)
    # what the launcher is told of the nightly: none when unknown
    publishing.add_argument("--protocol-id", type=int)
    publishing.add_argument("--protocol-hash")
    publishing.add_argument("--world-format", type=int)
    publishing.add_argument("--launcher-version")
    tasks.add_parser("rollback")
    args = parser.parse_args()

    repository = os.environ["GITHUB_REPOSITORY"]
    github = GitHub(repository)
    if args.task == "publish":
        fragments = Path(args.notes).read_text()
        protocol = None
        if args.protocol_id is not None and args.protocol_hash:
            protocol = {"id": args.protocol_id, "hash": args.protocol_hash}
        build = Build(fragments, protocol, args.world_format, args.launcher_version)
        notes = introduction(repository, args.version, args.commit) + fragments
        publish(github, args.version, args.commit, notes, args.dist, build=build)
        print(f"The nightly is {args.version} ({args.commit[:7]})")
    else:
        print(f"The nightly is back to {rollback(github)[:7]}")


if __name__ == "__main__":
    main()
