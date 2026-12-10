#!/usr/bin/env python3
"""The tests of generate_release.py and nightly_release.py, against a GitHub in memory:

    python3 tools/dev/test_release_scripts.py
"""

import contextlib
import io
import subprocess
import tempfile
import unittest
from pathlib import Path

import generate_release
import nightly_release
from nightly_release import NEXT, PREVIOUS, SUMS, TAG

OLD, NEW = "a" * 40, "b" * 40


class FakeGitHub:
    """GitHub's releases, tags and image. The write number `fail_at` fails, `times` times in a
    row; with `lost`, it is done and only its answer is lost."""

    def __init__(self):
        self.all, self.tags, self.image = [], {}, None
        self.writes, self.fail_at, self.times, self.lost = 0, None, 3, False

    def write(self, done):
        self.writes += 1
        fails = self.fail_at is not None and 0 <= self.writes - self.fail_at < self.times
        if not fails or self.lost:
            result = done()
        if fails:
            raise subprocess.CalledProcessError(1, "gh")
        return result

    def releases(self):
        return [dict(release) for release in self.all]

    def edit_release(self, release, **fields):
        def done():
            found = next(r for r in self.all if r["id"] == release["id"])
            tag, draft = fields["tag_name"], fields["draft"]
            others = [r for r in self.all if r is not found and not r["draft"]]
            if not draft and any(r["tag_name"] == tag for r in others):
                raise subprocess.CalledProcessError(1, "gh: the tag has a release")
            found.update(fields)
            return dict(found)

        return self.write(done)

    def delete_release(self, release):
        self.write(lambda: self.all.remove(next(r for r in self.all if r["id"] == release["id"])))

    def draft(self, tag, commit, title, notes, files):
        assets = [
            {"name": f.name, "digest": f"sha256:{nightly_release.sha256(f)}"} for f in files
        ]
        number = max((r["id"] for r in self.all), default=0) + 1
        release = {"id": number, "tag_name": tag, "target_commitish": commit, "name": title}
        release |= {"draft": True, "assets": assets, "created_at": f"{number:04}"}
        self.write(lambda: self.all.append(release))

    def tag_commit(self, tag):
        return self.tags.get(tag)

    def move_tag(self, tag, commit):
        self.write(lambda: self.tags.update({tag: commit}))

    def move_image(self, commit):
        self.write(lambda: setattr(self, "image", commit))

    def shown(self):
        return [r for r in self.all if not r["draft"]]

    def named(self, tag):
        return [r["name"] for r in self.all if r["draft"] and r["tag_name"] == tag]


class Nightly(unittest.TestCase):
    def publish(self, github, version, commit):
        with tempfile.TemporaryDirectory() as dist, contextlib.redirect_stderr(io.StringIO()):
            for name in ("linux-x86_64.tar.gz", "windows-x86_64.zip"):
                Path(dist, f"rustcraft-nightly-{name}").write_text(f"{version} {name}")
            nightly_release.publish(github, version, commit, "Notes", dist, pause=0)

    def published_once(self):
        github = FakeGitHub()
        self.publish(github, "old", OLD)
        github.writes = 0
        return github

    def check_whole(self, github, version, commit):
        (shown,) = github.shown()
        self.assertEqual((shown["tag_name"], shown["name"]), (TAG, f"Nightly {version}"))
        self.assertEqual(github.tags[TAG], commit)
        self.assertEqual(len(shown["assets"]), 3)
        self.assertIn(SUMS, [asset["name"] for asset in shown["assets"]])

    def test_a_nightly_replaces_the_one_before_which_is_kept_hidden(self):
        github = self.published_once()
        self.check_whole(github, "old", OLD)
        self.publish(github, "new", NEW)
        self.check_whole(github, "new", NEW)
        self.assertEqual((github.named(PREVIOUS), github.named(NEXT)), (["Nightly old"], []))
        self.assertEqual(github.image, NEW)
        (shown,) = github.shown()
        self.assertTrue(shown["prerelease"])
        self.assertEqual(shown["make_latest"], "false")
        # only one is kept
        self.publish(github, "newer", OLD)
        self.assertEqual(github.named(PREVIOUS), ["Nightly new"])

    def test_a_failure_at_any_step_leaves_one_whole_nightly(self):
        counted = self.published_once()
        self.publish(counted, "new", NEW)
        for step in range(1, counted.writes + 1):
            for lost in (False, True):
                with self.subTest(step=step, lost=lost):
                    github = self.published_once()
                    github.fail_at, github.lost = step, lost
                    with self.assertRaises(subprocess.CalledProcessError):
                        self.publish(github, "new", NEW)
                    if github.shown()[0]["name"] == "Nightly old":
                        self.check_whole(github, "old", OLD)
                        self.assertEqual(github.image, OLD)
                    else:
                        self.check_whole(github, "new", NEW)
                    # the next run ends the work
                    github.fail_at = None
                    self.publish(github, "new", NEW)
                    self.check_whole(github, "new", NEW)
                    self.assertEqual(github.named(NEXT), [])
                    self.assertEqual(github.named(PREVIOUS), ["Nightly old"])
                    self.assertEqual(github.image, NEW)

    def test_one_failure_of_the_swap_is_tried_again(self):
        github = self.published_once()
        # the draft is the first write, the tag the second
        github.fail_at, github.times = 2, 1
        self.publish(github, "new", NEW)
        self.check_whole(github, "new", NEW)

    def test_a_draft_that_lost_a_file_is_never_published(self):
        github = self.published_once()
        whole = github.draft
        github.draft = lambda tag, commit, title, notes, files: whole(
            tag, commit, title, notes, files[1:]
        )
        with self.assertRaises(RuntimeError):
            self.publish(github, "new", NEW)
        self.check_whole(github, "old", OLD)

    def test_a_night_without_one_of_the_systems_is_refused(self):
        github = self.published_once()
        with tempfile.TemporaryDirectory() as dist:
            Path(dist, "rustcraft-nightly-linux-x86_64.tar.gz").write_text("alone")
            with self.assertRaises(RuntimeError):
                nightly_release.publish(github, "new", NEW, "Notes", dist, pause=0)
        self.check_whole(github, "old", OLD)

    def test_a_rollback_shows_the_previous_nightly_and_can_be_undone(self):
        github = self.published_once()
        with self.assertRaises(RuntimeError):
            nightly_release.rollback(github, pause=0)
        self.publish(github, "new", NEW)
        nightly_release.rollback(github, pause=0)
        self.check_whole(github, "old", OLD)
        self.assertEqual((github.named(PREVIOUS), github.image), (["Nightly new"], OLD))
        nightly_release.rollback(github, pause=0)
        self.check_whole(github, "new", NEW)

    def test_a_rollback_that_fails_keeps_both(self):
        github = self.published_once()
        self.publish(github, "new", NEW)
        github.fail_at = github.writes + 3
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(subprocess.CalledProcessError):
                nightly_release.rollback(github, pause=0)
        self.check_whole(github, "new", NEW)
        self.assertEqual(github.named(PREVIOUS), ["Nightly old"])


class Archive(unittest.TestCase):
    def test_an_archive_without_a_binary_or_the_mod_of_a_pack_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            repository = Path(folder)
            for pack in ("assets/content/abyss", "games/lobby"):
                (repository / pack / "mod").mkdir(parents=True)
                (repository / pack / "mod/Cargo.toml").touch()
            # a pack without a mod needs none built
            (repository / "assets/content/rustcraft").mkdir()
            whole = {*generate_release.FILES, *generate_release.BINARIES}
            whole |= {"data/content/abyss/gameplay.wasm", "data/network/lobby/gameplay.wasm"}

            self.assertEqual(generate_release.missing(whole, repository, False), [])
            for name in whole:
                self.assertTrue(generate_release.missing(whole - {name}, repository, False), name)
            # the binaries of the other system are not those of this one
            lacking = generate_release.missing(whole, repository, True)
            self.assertEqual(lacking, [f"{name}.exe" for name in generate_release.BINARIES])

    def test_the_names_of_both_kinds_of_archive_are_read_from_their_root(self):
        import shutil

        with tempfile.TemporaryDirectory() as folder:
            tree = Path(folder, "tree")
            (tree / "bin").mkdir(parents=True)
            (tree / "bin/rustcraft").touch()
            for kind in ("gztar", "zip"):
                archive = Path(shutil.make_archive(f"{folder}/made", kind, root_dir=tree))
                self.assertIn("bin/rustcraft", generate_release.names_in(archive))


if __name__ == "__main__":
    unittest.main()
