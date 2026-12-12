#!/usr/bin/env python3
"""The state of the codebase: lines by language and by area, commits, lines added and removed
over the last day, week and month, and the history of each day. Reads one commit of a git
repository (its tree and its history), never the working tree, so that it gives the same answer
on a bare mirror as on a checkout. Standard library only.

    tools/dev/codebase_stats.py                         a summary of HEAD, for a person
    tools/dev/codebase_stats.py --json out.json         the JSON that rustcraft.dev/code/ reads
    tools/dev/codebase_stats.py --repo R --rev origin/main --cache DIR --json OUT

On the official machine, `deploy/systemd/rustcraft-codebase.sh` runs it every 2 minutes on a
mirror of the repository (web/site/README.md, "The code page").

What counts as a line: a line of a text file of a known language (`LANGUAGES`), lock files and
files over `MAX_BYTES` left out, at the commit read. The history counts the same files, from the
`--numstat` of each commit (merges left out), dated by the committer's time: when a commit
reached the branch, not when it was first written.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from collections import Counter, defaultdict
from datetime import datetime, timedelta, timezone
from pathlib import PurePosixPath

try:
    from zoneinfo import ZoneInfo
except ImportError:  # pragma: no cover
    ZoneInfo = None

REPOSITORY_URL = "https://github.com/rustcraft-dev/rustcraft"

# Extension (or whole file name) -> (language, kind). The kinds: code, data, docs.
LANGUAGES: dict[str, tuple[str, str]] = {
    ".rs": ("Rust", "code"),
    ".ts": ("TypeScript", "code"),
    ".tsx": ("TypeScript", "code"),
    ".svelte": ("Svelte", "code"),
    ".js": ("JavaScript", "code"),
    ".mjs": ("JavaScript", "code"),
    ".py": ("Python", "code"),
    ".sh": ("Shell", "code"),
    ".bash": ("Shell", "code"),
    ".wgsl": ("WGSL", "code"),
    ".wit": ("WIT", "code"),
    ".sql": ("SQL", "code"),
    ".css": ("CSS", "code"),
    ".html": ("HTML", "code"),
    ".kt": ("Kotlin", "code"),
    ".kts": ("Kotlin", "code"),
    ".java": ("Java", "code"),
    "Justfile": ("Just", "code"),
    "Dockerfile": ("Docker", "code"),
    ".ron": ("RON", "data"),
    ".toml": ("TOML", "data"),
    ".json": ("JSON", "data"),
    ".yml": ("YAML", "data"),
    ".yaml": ("YAML", "data"),
    ".md": ("Markdown", "docs"),
}
# Generated, not written: never counted.
LOCK_FILES = {"Cargo.lock", "bun.lock", "bun.lockb", "package-lock.json", "uv.lock", "yarn.lock"}
# A text file larger than this is data dumped by a tool, not something someone wrote.
MAX_BYTES = 1_000_000
# Bumped when what is counted changes, so that the caches are thrown away.
CACHE_VERSION = 2


def language_of(path: str) -> tuple[str, str] | None:
    p = PurePosixPath(path)
    if p.name in LOCK_FILES:
        return None
    return LANGUAGES.get(p.name) or LANGUAGES.get(p.suffix)


def area_of(path: str) -> str:
    parts = path.split("/")
    if len(parts) == 1:
        return "(root)"
    return parts[0]


def git(repo: str, *args: str, input: bytes | None = None) -> bytes:
    return subprocess.run(
        ["git", "-C", repo, *args], check=True, capture_output=True, input=input
    ).stdout


# --- the tree ---------------------------------------------------------------------------------


def count_lines(data: bytes) -> int | None:
    """The lines of a text file; None for a binary one."""
    if b"\0" in data[:8000]:
        return None
    if not data:
        return 0
    return data.count(b"\n") + (0 if data.endswith(b"\n") else 1)


def tree_stats(repo: str, rev: str, blob_cache: dict[str, int | None]) -> dict:
    entries = []  # (path, blob, language, kind)
    for line in git(repo, "ls-tree", "-r", "-l", "-z", rev).split(b"\0"):
        if not line:
            continue
        meta, path = line.split(b"\t", 1)
        mode, kind, blob, size = meta.split()
        path = path.decode("utf-8", "replace")
        if kind != b"blob" or mode == b"120000":
            continue
        lang = language_of(path)
        if lang is None or size == b"-" or int(size) > MAX_BYTES:
            continue
        entries.append((path, blob.decode(), *lang))

    missing = sorted({blob for _, blob, _, _ in entries if blob not in blob_cache})
    if missing:
        out = git(repo, "cat-file", "--batch", input="\n".join(missing).encode() + b"\n")
        pos = 0
        for blob in missing:
            header_end = out.index(b"\n", pos)
            size = int(out[pos:header_end].split()[2])
            data = out[header_end + 1 : header_end + 1 + size]
            blob_cache[blob] = count_lines(data)
            pos = header_end + 1 + size + 1

    languages: dict[str, dict] = {}
    areas: dict[str, dict] = {}
    kinds = Counter()
    files = lines = 0
    for path, blob, lang, kind in entries:
        n = blob_cache.get(blob)
        if n is None:
            continue
        files += 1
        lines += n
        kinds[kind] += n
        entry = languages.setdefault(lang, {"name": lang, "kind": kind, "files": 0, "lines": 0})
        entry["files"] += 1
        entry["lines"] += n
        area = areas.setdefault(area_of(path), {"name": area_of(path), "files": 0, "lines": 0, "code": 0})
        area["files"] += 1
        area["lines"] += n
        if kind == "code":
            area["code"] += n
    return {
        "files": files,
        "lines": lines,
        "by_kind": dict(kinds),
        "languages": sorted(languages.values(), key=lambda e: -e["lines"]),
        "areas": sorted(areas.values(), key=lambda e: -e["lines"]),
    }


# --- the history ------------------------------------------------------------------------------

RENAME_BRACES = re.compile(r"\{([^{}]*) => ([^{}]*)\}")


def new_path(path: str) -> str:
    """The path after a rename, as `--numstat` writes `a/{b => c}/d` or `a => b`."""
    if " => " not in path:
        return path
    if "{" in path:
        return re.sub(r"//+", "/", RENAME_BRACES.sub(lambda m: m.group(2), path))
    return path.split(" => ", 1)[1]


def commit_stats(repo: str, rev: str, cache: dict[str, list]) -> list[dict]:
    """Every commit reachable from `rev` (merges included, without their numstat), newest
    first: sha, time, author, title, added, removed, files."""
    shas = git(repo, "rev-list", rev).decode().split()
    unknown = [s for s in shas if s not in cache]
    if unknown:
        # One `git log` over the commits not cached, and those only
        sep = "\x1e"
        out = git(
            repo, "log", "--no-walk=unsorted", "--stdin", "--numstat", "-M",
            f"--format={sep}%H%x00%ct%x00%P%x00%aN%x00%s",
            input="\n".join(unknown).encode() + b"\n",
        ).decode("utf-8", "replace")
        for chunk in out.split(sep)[1:]:
            head, _, body = chunk.partition("\n")
            sha, ct, parents, author, title = head.split("\0", 4)
            added = removed = files = code_added = code_removed = 0
            if len(parents.split()) <= 1:
                for line in body.splitlines():
                    fields = line.split("\t", 2)
                    if len(fields) != 3 or fields[0] == "-":
                        continue
                    lang = language_of(new_path(fields[2]))
                    if lang is None:
                        continue
                    added += int(fields[0])
                    removed += int(fields[1])
                    files += 1
                    if lang[1] == "code":
                        code_added += int(fields[0])
                        code_removed += int(fields[1])
            cache[sha] = [int(ct), author, title, added, removed, files, len(parents.split()) > 1,
                          code_added, code_removed]
    result = []
    for sha in shas:
        if sha not in cache:  # pragma: no cover, a commit `git log` did not print
            continue
        ct, author, title, added, removed, files, merge, code_added, code_removed = cache[sha]
        result.append(
            {"sha": sha, "time": ct, "author": author, "title": title, "added": added,
             "removed": removed, "files": files, "merge": merge, "code_added": code_added,
             "code_removed": code_removed}
        )
    return result


KIND = re.compile(r"^([a-z]+)(\([^)]*\))?!?:")


def author_key(name: str) -> str:
    """One key for the spellings of one name (`Miz'Kyosia`, `mizkyosia`)."""
    return re.sub(r"[^a-z0-9]", "", name.lower()) or name


def history(commits: list[dict], now: datetime, tz, day_lines: dict[str, dict]) -> dict:
    ts_now = now.timestamp()
    windows = {}
    for key, seconds in (("24h", 86400), ("7d", 7 * 86400), ("30d", 30 * 86400)):
        inside = [c for c in commits if c["time"] >= ts_now - seconds]
        windows[key] = {
            "commits": len(inside),
            "added": sum(c["added"] for c in inside),
            "removed": sum(c["removed"] for c in inside),
            "code_added": sum(c["code_added"] for c in inside),
            "code_removed": sum(c["code_removed"] for c in inside),
            "authors": len({author_key(c["author"]) for c in inside}),
        }

    # each day, from the first commit to today, in the time zone of the project
    by_day: dict[str, dict] = defaultdict(lambda: {"commits": 0, "added": 0, "removed": 0})
    for c in commits:
        day = datetime.fromtimestamp(c["time"], tz).date().isoformat()
        d = by_day[day]
        d["commits"] += 1
        d["added"] += c["added"]
        d["removed"] += c["removed"]
    daily = []
    if commits:
        first = datetime.fromtimestamp(min(c["time"] for c in commits), tz).date()
        last = now.astimezone(tz).date()
        day = first
        while day <= last:
            d = by_day.get(day.isoformat(), {"commits": 0, "added": 0, "removed": 0})
            daily.append({"date": day.isoformat(), **d})
            day += timedelta(days=1)
        # the size of the code at the end of each day: that of its last commit, or of the day before
        lines = None
        for d in daily:
            sizes = day_lines.get(d["date"])
            if sizes:
                lines = sizes
            d["lines"] = lines["lines"] if lines else 0
            d["code"] = lines["code"] if lines else 0

    # each hour of the last 48
    start = (now - timedelta(hours=47)).replace(minute=0, second=0, microsecond=0)
    hourly = [{"hour": (start + timedelta(hours=i)).isoformat(), "commits": 0, "added": 0, "removed": 0} for i in range(48)]
    for c in commits:
        i = int((c["time"] - start.timestamp()) // 3600)
        if 0 <= i < 48:
            hourly[i]["commits"] += 1
            hourly[i]["added"] += c["added"]
            hourly[i]["removed"] += c["removed"]

    month = [c for c in commits if c["time"] >= ts_now - 30 * 86400]
    kinds = Counter((m.group(1) if (m := KIND.match(c["title"])) else "other") for c in month if not c["merge"])

    names: dict[str, Counter] = defaultdict(Counter)
    totals: Counter = Counter()
    recent: Counter = Counter()
    for c in commits:
        k = author_key(c["author"])
        names[k][c["author"]] += 1
        totals[k] += 1
        if c["time"] >= ts_now - 30 * 86400:
            recent[k] += 1
    authors = [
        {"name": names[k].most_common(1)[0][0], "commits": n, "commits_30d": recent[k]}
        for k, n in totals.most_common()
    ]

    return {
        "windows": windows,
        "daily": daily,
        "hourly": hourly,
        "kinds_30d": dict(kinds.most_common()),
        "authors": authors,
    }


def day_sizes(repo: str, commits: list[dict], tz, blob_cache: dict, tree_cache: dict) -> dict[str, dict]:
    """The lines (all, and of code) of the tree at the last commit of each day, by day. A tree
    counted once is kept in `tree_cache`, by commit."""
    last_of_day: dict[str, str] = {}
    for c in sorted(commits, key=lambda c: c["time"]):
        last_of_day[datetime.fromtimestamp(c["time"], tz).date().isoformat()] = c["sha"]
    sizes = {}
    for day, sha in last_of_day.items():
        if sha not in tree_cache:
            t = tree_stats(repo, sha, blob_cache)
            tree_cache[sha] = [t["lines"], t["by_kind"].get("code", 0)]
        lines, code = tree_cache[sha]
        sizes[day] = {"lines": lines, "code": code}
    return sizes


# --- the whole --------------------------------------------------------------------------------


def load_cache(path: str | None) -> dict:
    if not path:
        return {}
    try:
        with open(path) as f:
            data = json.load(f)
        return data if data.get("version") == CACHE_VERSION else {}
    except (OSError, ValueError):
        return {}


def save_json(path: str, value) -> None:
    """Written to a temporary file and renamed, so that a reader never sees half of it."""
    folder = os.path.dirname(os.path.abspath(path))
    fd, tmp = tempfile.mkstemp(dir=folder, prefix=".tmp-")
    try:
        with os.fdopen(fd, "w") as f:
            json.dump(value, f, separators=(",", ":"))
        os.chmod(tmp, 0o644)
        os.replace(tmp, path)
    except BaseException:
        os.unlink(tmp)
        raise


def stats(repo: str, rev: str, cache_path: str | None, tz_name: str) -> dict:
    tz = ZoneInfo(tz_name) if ZoneInfo else timezone.utc
    cache = load_cache(cache_path)
    blob_cache = cache.setdefault("blobs", {})
    commit_cache = cache.setdefault("commits", {})
    head = git(repo, "rev-parse", f"{rev}^{{commit}}").decode().strip()
    tree = tree_stats(repo, head, blob_cache)
    commits = commit_stats(repo, head, commit_cache)
    now = datetime.now(timezone.utc)
    hist = history(commits, now, tz, day_sizes(repo, commits, tz, blob_cache, cache.setdefault("trees", {})))
    if hist["daily"]:
        # today ends, for now, at the commit read, whatever the order of the committers' clocks
        hist["daily"][-1]["lines"] = tree["lines"]
        hist["daily"][-1]["code"] = tree["by_kind"].get("code", 0)
    if cache_path:
        cache["version"] = CACHE_VERSION
        # only the blobs of today's tree: the cache does not grow with every edit
        live = set()
        for line in git(repo, "ls-tree", "-r", "-z", head).split(b"\0"):
            if line:
                live.add(line.split(b"\t", 1)[0].split()[2].decode())
        cache["blobs"] = {k: v for k, v in blob_cache.items() if k in live}
        known = {c["sha"] for c in commits}
        cache["trees"] = {k: v for k, v in cache.get("trees", {}).items() if k in known}
        save_json(cache_path, cache)

    top = commits[0] if commits else None
    return {
        "version": 1,
        "generated_at": now.isoformat(timespec="seconds"),
        "timezone": tz_name,
        "repository": REPOSITORY_URL,
        "head": {
            "sha": head,
            "title": top["title"] if top else "",
            "time": datetime.fromtimestamp(top["time"], timezone.utc).isoformat() if top else None,
            "author": top["author"] if top else "",
        },
        "totals": {
            "files": tree["files"],
            "lines": tree["lines"],
            "code": tree["by_kind"].get("code", 0),
            "data": tree["by_kind"].get("data", 0),
            "docs": tree["by_kind"].get("docs", 0),
            "commits": len(commits),
            "contributors": len(hist["authors"]),
            "first_commit": datetime.fromtimestamp(commits[-1]["time"], timezone.utc).isoformat() if commits else None,
        },
        "languages": tree["languages"],
        "areas": tree["areas"],
        **hist,
        "recent": [
            {k: c[k] for k in ("sha", "time", "author", "title", "added", "removed")}
            for c in commits[:25]
        ],
    }


def fmt(n: int) -> str:
    return f"{n:,}".replace(",", " ")


def summary(s: dict) -> str:
    t = s["totals"]
    out = [
        f"{s['head']['sha'][:9]}  {s['head']['title']}",
        f"{fmt(t['lines'])} lines in {fmt(t['files'])} files: {fmt(t['code'])} of code, "
        f"{fmt(t['data'])} of data, {fmt(t['docs'])} of docs",
        f"{fmt(t['commits'])} commits by {t['contributors']} people since {t['first_commit'][:10]}",
        "",
    ]
    for key, w in s["windows"].items():
        out.append(f"last {key:>3}: {w['commits']:>4} commits  +{fmt(w['added'])}  -{fmt(w['removed'])}  "
                   f"net {w['added'] - w['removed']:+,}  (code +{w['code_added']:,} -{w['code_removed']:,})".replace(",", " "))
    out.append("")
    for lang in s["languages"][:12]:
        out.append(f"  {lang['name']:<11} {fmt(lang['lines']):>10}  {lang['files']:>5} files")
    out.append("")
    for area in s["areas"][:12]:
        out.append(f"  {area['name']:<11} {fmt(area['lines']):>10}  {fmt(area['code']):>10} of code")
    return "\n".join(out)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--repo", default=".", help="the repository (a checkout or a bare mirror)")
    parser.add_argument("--rev", default="HEAD", help="the commit to read (HEAD)")
    parser.add_argument("--cache", help="a JSON file of line counts kept between runs")
    parser.add_argument("--json", metavar="OUT", help="write the JSON there ('-' for stdout)")
    parser.add_argument("--tz", default="Europe/Paris", help="the time zone of the days")
    args = parser.parse_args()
    s = stats(args.repo, args.rev, args.cache, args.tz)
    if args.json == "-":
        json.dump(s, sys.stdout, indent=1)
    elif args.json:
        save_json(args.json, s)
    else:
        print(summary(s))
    return 0


if __name__ == "__main__":
    sys.exit(main())
