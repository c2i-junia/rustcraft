#!/usr/bin/env python3
"""The tests of generate_release.py, nightly_release.py and launcher_index.py, against a GitHub in
memory:

    python3 tools/dev/test_release_scripts.py
"""

import contextlib
import hashlib
import io
import json
import subprocess
import tempfile
import unittest
from datetime import date, timedelta
from pathlib import Path

import generate_release
import launcher_index
import nightly_release
from nightly_release import BUILDS, KEEP_DAYS, LAUNCHERS, NEXT, PREVIOUS, SUMS, TAG, Build

OLD, NEW = "a" * 40, "b" * 40
REPOSITORY = "owner/repo"


class FakeGitHub:
    """GitHub's releases, tags and image. The write number `fail_at` fails, `times` times in a
    row; with `lost`, it is done and only its answer is lost."""

    def __init__(self):
        self.all, self.tags, self.image = [], {}, None
        self.writes, self.fail_at, self.times, self.lost = 0, None, 3, False
        # what each asset holds, by its URL
        self.files = {}

    def asset(self, tag, name, data):
        url = f"https://github.com/{REPOSITORY}/releases/download/{tag}/{name}"
        self.files[url] = data
        number = len(self.files) + sum(len(r["assets"]) for r in self.all)
        digest = f"sha256:{hashlib.sha256(data).hexdigest()}"
        return {"id": number, "name": name, "size": len(data), "digest": digest} | {
            "browser_download_url": url
        }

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
        assets = [self.asset(tag, f.name, f.read_bytes()) for f in files]
        number = max((r["id"] for r in self.all), default=0) + 1
        release = {"id": number, "tag_name": tag, "target_commitish": commit, "name": title}
        release |= {"draft": True, "assets": assets, "created_at": f"{number:04}"}
        self.write(lambda: self.all.append(release))

    def create_release(self, tag, commit, title, notes, draft=False, prerelease=True):
        number = max((r["id"] for r in self.all), default=0) + 1
        release = {"id": number, "tag_name": tag, "target_commitish": commit, "name": title}
        release |= {"draft": draft, "prerelease": prerelease, "assets": [], "body": notes}
        release |= {"created_at": f"{number:04}", "published_at": f"2026-12-{number:02}T00:00:00Z"}
        release |= {"html_url": f"https://github.com/{REPOSITORY}/releases/tag/{tag}"}
        self.write(lambda: self.all.append(release))
        return release

    def upload(self, tag, files):
        def done():
            (release,) = [r for r in self.all if r["tag_name"] == tag and not r["draft"]]
            names = {f.name for f in files}
            kept = [a for a in release["assets"] if a["name"] not in names]
            release["assets"] = kept + [self.asset(tag, f.name, f.read_bytes()) for f in files]
            self.uploaded += [f.name for f in files]

        self.uploaded = getattr(self, "uploaded", [])
        self.write(done)

    def delete_asset(self, asset):
        def done():
            for release in self.all:
                release["assets"] = [a for a in release["assets"] if a["id"] != asset["id"]]

        self.write(done)

    def fetch(self, url):
        held = [a for r in self.all for a in r["assets"] if a["browser_download_url"] == url]
        return self.files[url] if held else None

    def tag_commit(self, tag):
        return self.tags.get(tag)

    def move_tag(self, tag, commit):
        self.write(lambda: self.tags.update({tag: commit}))

    def move_image(self, commit):
        self.write(lambda: setattr(self, "image", commit))

    def shown(self):
        return [r for r in self.all if not r["draft"] and r["tag_name"] != BUILDS]

    def builds(self):
        """The names of the files of BUILDS."""
        (release,) = [r for r in self.all if r["tag_name"] == BUILDS]
        return {asset["name"]: asset for asset in release["assets"]}

    def named(self, tag):
        return [r["name"] for r in self.all if r["draft"] and r["tag_name"] == tag]


def nightly(day):
    return f"0.27.0-nightly.{day:%Y%m%d}"


BUILD = Build("Fragments", {"id": 1, "hash": f"0x{0:016x}"}, 1, "0.1.0")


class Nightly(unittest.TestCase):
    def publish(self, github, version, commit, build=BUILD, launcher=True):
        with tempfile.TemporaryDirectory() as dist, contextlib.redirect_stderr(io.StringIO()):
            for name in ("linux-x86_64.tar.gz", "windows-x86_64.zip"):
                Path(dist, f"rustcraft-nightly-{name}").write_text(f"{version} {name}")
            for name in LAUNCHERS.values() if launcher else ():
                Path(dist, name).write_text(f"launcher {version}")
            nightly_release.publish(github, version, commit, "Intro\nNotes", dist, 0, build)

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
                    self.check_kept(github, "new", NEW)

    def check_kept(self, github, version, commit):
        """BUILDS holds the nightly `version` whole, as the launcher reads it."""
        files = github.builds()
        read = lambda name: github.fetch(files[name]["browser_download_url"]).decode()
        described = json.loads(read(f"rustcraft-{version}.json"))
        self.assertEqual((described["version"], described["commit"]), (version, commit))
        self.assertEqual(described["protocol"], BUILD.protocol)
        for name in ("linux-x86_64.tar.gz", "windows-x86_64.zip"):
            self.assertEqual(read(f"rustcraft-{version}-{name}"), f"{version} {name}")
        self.assertEqual(read(f"notes-{version}.md"), BUILD.notes)

    def test_each_nightly_is_kept_under_its_version_with_the_launcher(self):
        github = self.published_once()
        self.publish(github, "new", NEW)
        self.check_kept(github, "old", OLD)
        self.check_kept(github, "new", NEW)
        (release,) = [r for r in github.all if r["tag_name"] == BUILDS]
        self.assertFalse(release["draft"])
        self.assertTrue(release["prerelease"])
        files = github.builds()
        for name in LAUNCHERS.values():
            self.assertEqual(github.fetch(files[name]["browser_download_url"]), b"launcher new")
        launcher = github.fetch(files["rustcraft-launcher.json"]["browser_download_url"])
        self.assertEqual(json.loads(launcher)["version"], BUILD.launcher_version)
        # the launcher is not an archive of the nightly
        self.check_whole(github, "new", NEW)

    def test_a_run_again_uploads_only_what_is_missing(self):
        github = self.published_once()
        github.uploaded = []
        self.publish(github, "old", OLD)
        # the JSONs may say a new time; the archives and binaries stay as they are
        self.assertFalse([name for name in github.uploaded if not name.endswith(".json")])

    def test_a_night_without_the_launcher_keeps_the_game(self):
        github = FakeGitHub()
        self.publish(github, "old", OLD, launcher=False)
        self.check_kept(github, "old", OLD)
        self.publish(github, "new", NEW, build=Build("Fragments", BUILD.protocol, 1, None))
        self.check_kept(github, "new", NEW)
        self.assertFalse(set(LAUNCHERS.values()) & set(github.builds()))

    def test_the_nightlies_older_than_the_days_kept_are_removed(self):
        github = FakeGitHub()
        first = date(2026, 12, 1)
        days = [first, first + timedelta(days=1), first + timedelta(days=KEEP_DAYS + 1)]
        for day in days:
            self.publish(github, nightly(day), NEW)
        kept = github.builds()
        self.assertFalse([name for name in kept if nightly(days[0]) in name])
        for day in days[1:]:
            self.check_kept(github, nightly(day), NEW)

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


class Index(unittest.TestCase):
    STABLE = "v0.26"

    def facts(self, tag):
        return "c" * 40, {"id": 2, "hash": f"0x{2:016x}"}, 1

    def stable(self, github, tag, archives=True, digests=True, **fields):
        release = github.create_release(tag, None, tag, f"Notes of {tag}", prerelease=False)
        release.update(fields)
        files = {f"rustcraft-{tag}-{end}": f"{tag} {end}".encode()
                 for end in ("linux-x86_64.tar.gz", "windows-x86_64.zip") if archives}
        sums = [f"{hashlib.sha256(data).hexdigest()}  {name}\n" for name, data in files.items()]
        files[SUMS] = "".join(sums).encode()
        for name, data in files.items():
            release["assets"].append(github.asset(tag, name, data))
            if not digests:
                release["assets"][-1]["digest"] = None
        return release

    def index(self, github, upload=True):
        with contextlib.redirect_stderr(io.StringIO()):
            return launcher_index.build_index(github, REPOSITORY, self.facts, upload)

    def published(self):
        github = FakeGitHub()
        for day in (date(2026, 12, 10), date(2026, 12, 11)):
            Nightly.publish(self, github, nightly(day), NEW)
        self.stable(github, self.STABLE)
        return github

    def check_files(self, github, entry):
        for file in entry["files"].values():
            data = github.files[file["url"]]
            self.assertEqual(file["size"], len(data))
            self.assertEqual(file["sha256"], hashlib.sha256(data).hexdigest())

    def test_the_index_lists_each_whole_nightly_and_stable_newest_first(self):
        github = self.published()
        index = self.index(github)
        self.assertEqual(index["schema"], launcher_index.SCHEMA)
        versions = [entry["version"] for entry in index["versions"]]
        older, newer = nightly(date(2026, 12, 10)), nightly(date(2026, 12, 11))
        self.assertEqual(set(versions), {older, newer, "0.26.0"})
        built = [entry["built_at"] for entry in index["versions"]]
        self.assertEqual(built, sorted(built, reverse=True))
        self.assertLess(versions.index(newer), versions.index(older))
        for entry in index["versions"]:
            self.assertEqual(set(entry["files"]), {"linux-x86_64", "windows-x86_64"})
            self.check_files(github, entry)
            self.assertIn(entry["channel"], ("nightly", "stable"))
        self.assertEqual(index["launcher"]["version"], BUILD.launcher_version)
        self.check_files(github, index["launcher"])
        stable = next(e for e in index["versions"] if e["channel"] == "stable")
        self.assertEqual(stable["protocol"], self.facts(self.STABLE)[1])

    def test_a_nightly_that_lacks_an_archive_or_its_json_is_left_out(self):
        github = self.published()
        days = [nightly(date(2026, 12, 10)), nightly(date(2026, 12, 11))]
        files = github.builds()
        github.delete_asset(files[f"rustcraft-{days[0]}-windows-x86_64.zip"])
        github.delete_asset(files[f"rustcraft-{days[1]}.json"])
        versions = [entry["version"] for entry in self.index(github)["versions"]]
        self.assertFalse(set(days) & set(versions))

    def test_a_release_that_is_not_a_published_stable_with_archives_is_left_out(self):
        github = self.published()
        self.stable(github, "v0.27", draft=True)
        self.stable(github, "v0.28", prerelease=True)
        self.stable(github, "v0.25", archives=False)
        self.stable(github, "v0.30-beta")
        stables = [e["version"] for e in self.index(github)["versions"] if e["channel"] == "stable"]
        self.assertEqual(stables, ["0.26.0"])

    def test_the_checksums_file_stands_for_missing_digests_and_none_at_all_leaves_out(self):
        github = self.published()
        self.stable(github, "v0.25.1", digests=False)
        stable = [e for e in self.index(github)["versions"] if e["version"] == "0.25.1"]
        self.check_files(github, stable[0])
        release = next(r for r in github.all if r["tag_name"] == "v0.25.1")
        release["assets"] = [a for a in release["assets"] if a["name"] != SUMS]
        self.assertNotIn("0.25.1", [e["version"] for e in self.index(github)["versions"]])

    def test_the_notes_of_a_stable_are_uploaded_once_and_never_in_a_dry_run(self):
        github = self.published()
        self.index(github, upload=False)
        self.assertNotIn("notes-0.26.0.md", github.builds())
        index = self.index(github)
        stable = next(e for e in index["versions"] if e["channel"] == "stable")
        self.assertEqual(github.fetch(stable["notes_url"]), f"Notes of {self.STABLE}".encode())
        github.uploaded = []
        self.index(github)
        self.assertEqual(github.uploaded, [])

    def test_the_stable_notes_make_the_release_of_the_builds_when_missing(self):
        github = FakeGitHub()
        self.stable(github, self.STABLE)
        index = self.index(github)
        self.assertIsNone(index["launcher"])
        self.assertIn("notes-0.26.0.md", github.builds())

    def test_the_launcher_without_one_of_its_binaries_is_null(self):
        github = self.published()
        github.delete_asset(github.builds()[LAUNCHERS["windows"]])
        self.assertIsNone(self.index(github)["launcher"])

    def test_the_protocol_is_counted_as_version_rs_counts_it(self):
        # the example of crates/protocol/src/version.rs, run through it on 2026-12-11; and the
        # protocol of each build is checked against the build's own in the CI (nightly.yml)
        names = ["party-team-key.md", "0001-baseline-149.md", "ender-chest.md", "README.md"]
        expected = {"id": 151, "hash": "0x0a9b03c0259a249a"}
        self.assertEqual(launcher_index.protocol_of(names), expected)
        self.assertEqual(launcher_index.protocol_of(names[::-1]), launcher_index.protocol_of(names))
        # names are hashed whole, not joined
        baseline = "0001-baseline-149.md"
        joined = launcher_index.protocol_of([baseline, "ab.md", "c.md"])
        self.assertNotEqual(joined, launcher_index.protocol_of([baseline, "a.md", "bc.md"]))
        for broken in (["ender-chest.md"], ["0001-baseline-1.md", "0001-baseline-2.md"],
                       ["0001-baseline-1.md", "notes.txt"], ["0001-baseline-0.md"]):
            self.assertIsNone(launcher_index.protocol_of(broken), broken)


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
