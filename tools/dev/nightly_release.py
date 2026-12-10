#!/usr/bin/env python3
"""Publishes the nightly: the GitHub pre-release `nightly`, its tag, and the server image `:nightly`.
Run by .github/workflows/nightly.yml, with `gh` and `docker` logged in:

    nightly_release.py publish --version V --commit SHA --notes FILE --dist DIR
    nightly_release.py rollback

The archives keep their names from one night to the next, so a nightly replaces the one before. It
is never replaced file by file: the new one is uploaded whole to a draft, which nobody sees, and
checked; then the two are swapped, the old one becoming the draft `nightly-previous`. If the swap
fails, the old one is put back. `rollback` swaps the nightly with `nightly-previous` again.
"""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path

TAG = "nightly"
# The names the drafts go by: a draft makes no tag
NEXT = "nightly-next"
PREVIOUS = "nightly-previous"
SUMS = "SHA256SUMS.txt"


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


def publish(github, version, commit, notes, dist, pause=5):
    archives = sorted(Path(dist).glob("rustcraft-*"))
    systems = {name for name in ("linux", "windows") if any(name in a.name for a in archives)}
    if len(archives) != 2 or len(systems) != 2:
        raise RuntimeError(f"expected a Linux and a Windows archive: {[a.name for a in archives]}")
    sums = Path(dist, SUMS)
    sums.write_text("".join(f"{sha256(a)}  {a.name}\n" for a in archives))
    files = [*archives, sums]

    shown = tagged(github.releases(), TAG, draft=False)
    if shown and holds(shown[0], files):
        # this job run again after the image failed: the nightly before stays the previous one
        github.move_image(commit)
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
    tasks.add_parser("rollback")
    args = parser.parse_args()

    repository = os.environ["GITHUB_REPOSITORY"]
    github = GitHub(repository)
    if args.task == "publish":
        notes = introduction(repository, args.version, args.commit) + Path(args.notes).read_text()
        publish(github, args.version, args.commit, notes, args.dist)
        print(f"The nightly is {args.version} ({args.commit[:7]})")
    else:
        print(f"The nightly is back to {rollback(github)[:7]}")


if __name__ == "__main__":
    main()
