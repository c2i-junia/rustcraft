"""The command line of the asset generators: `assetgen list | run | check | audio-lint | sound-master`.

The generators stay where they are, one script each in `tools/assetgen/` (the docs, the content
and the code cite them by that path); `manifest.toml`, beside this file, says what each one
writes under `assets/`, how it runs (Python or Blender) and what it needs. A target is the name of
its script without `generate_` and `.py`.

- `assetgen list [--kind KIND]`: the targets and the files they write.
- `assetgen run TARGET... [-- ARGS]`: runs the scripts, from the root of the repository, with the
  Python of the project (or Blender for the models). ARGS go to every script named.
- `assetgen check`: what the manifest and `assets/` disagree on, without running any generator
  (some are slow, some draw from the network or a pack fetched by hand): a file listed that is
  gone, a file of a covered folder that no target writes (drawn or touched by hand, or a
  generator not yet in the manifest), a file two targets write, a target with no file left.
  Exits 1 when it finds any.
- `assetgen audio-lint [ARGS]`: `audio_lint.py` (the loudness, peaks and harsh band of the sounds).
- `assetgen sound-master NAME INPUT [OUTPUT]`: masters an audio file as the generated sounds are
  (`sound_master.master`), in the family of NAME (`mob/gnawer/cry1`, `music/day`).

Run it with `uv run --project tools/assetgen assetgen ...`, or `just assetgen ...`.
"""

import argparse
import fnmatch
import os
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

MANIFEST = Path(__file__).resolve().with_name("manifest.toml")


def repo_root():
    """The root of the repository: above this package when it is run from the checkout (uv
    installs the project editable), else the first parent of the working directory that has
    `tools/assetgen/`."""
    here = Path(__file__).resolve()
    if here.parent.parent.name == "assetgen" and here.parent.parent.parent.name == "tools":
        return here.parents[3]
    for folder in [Path.cwd(), *Path.cwd().parents]:
        if (folder / "tools" / "assetgen" / "pyproject.toml").exists():
            return folder
    sys.exit("assetgen: run it from inside the repository")


ROOT = repo_root()
SCRIPTS = ROOT / "tools" / "assetgen"


def load_manifest(path=MANIFEST):
    with open(path, "rb") as file:
        manifest = tomllib.load(file)
    for name, target in manifest["targets"].items():
        target.setdefault("script", f"generate_{name}.py")
        target.setdefault("runner", "python")
        target.setdefault("outputs", [])
    return manifest


def is_glob(pattern):
    return any(c in pattern for c in "*?[")


def tracked_files(folders):
    """The files of `folders` (paths from the root) git knows of, plus the untracked ones it does
    not ignore: what a commit would hold."""
    out = subprocess.run(
        ["git", "-C", str(ROOT), "ls-files", "--cached", "--others", "--exclude-standard", "--", *folders],
        capture_output=True, text=True, check=True,
    ).stdout
    return sorted({line for line in out.splitlines() if (ROOT / line).is_file()})


def claims(target, files):
    """The files of `files` a target writes: its outputs, each a path or a glob (`*` within a
    folder, `**` across folders)."""
    found = set()
    for pattern in target["outputs"]:
        if is_glob(pattern):
            found.update(f for f in files if match(f, pattern))
        elif pattern in files:
            found.add(pattern)
    return found


def match(path, pattern):
    """`fnmatch` where `*` stays inside a folder and `**/` spans any number of them."""
    if "**" in pattern:
        head, _, tail = pattern.partition("**/")
        if not path.startswith(head):
            return False
        rest = path[len(head):].split("/")
        return any(fnmatch.fnmatchcase("/".join(rest[i:]), tail) for i in range(len(rest)))
    return path.count("/") == pattern.count("/") and fnmatch.fnmatchcase(path, pattern)


def cmd_list(manifest, args):
    targets = manifest["targets"]
    for name in sorted(targets):
        target = targets[name]
        if args.kind and target.get("kind") != args.kind:
            continue
        extra = f"  [{target['runner']}]" if target["runner"] != "python" else ""
        if target.get("needs"):
            extra += f"  needs: {target['needs']}"
        if target.get("uses"):
            extra += f"  uses: {target['uses']}"
        print(f"{name} ({target.get('kind', '?')}, {target['script']}){extra}")
        if target.get("note"):
            print(f"    note: {target['note']}")
        for output in target["outputs"]:
            print(f"    {output}")
    archived = manifest.get("archived", {})
    if archived and not args.kind:
        print("\narchived (run once, kept for the record; not targets):")
        for path, note in sorted(archived.items()):
            print(f"    tools/assetgen/{path}: {note}")
    return 0


def command_of(target, extra):
    script = SCRIPTS / target["script"]
    if target["runner"] == "blender":
        blender = os.environ.get("BLENDER", "blender")
        return [blender, "--background", "--factory-startup", "--python", str(script), "--", *extra]
    return [sys.executable, str(script), *extra]


def cmd_run(manifest, args):
    targets = manifest["targets"]
    unknown = [name for name in args.targets if name not in targets]
    if unknown:
        sys.exit(f"assetgen: no target {', '.join(unknown)} (`assetgen list`)")
    for name in args.targets:
        target = targets[name]
        if target.get("needs") and not args.args:
            sys.exit(f"assetgen: {name} needs {target['needs']}: `assetgen run {name} -- ARGS`")
        if target["runner"] == "blender" and not shutil.which(os.environ.get("BLENDER", "blender")):
            sys.exit(f"assetgen: {name} runs in Blender, which is not on PATH (or set BLENDER)")
        command = command_of(target, args.args)
        print(f"assetgen: {name}: {' '.join(command)}", flush=True)
        code = subprocess.run(command, cwd=ROOT).returncode
        if code:
            print(f"assetgen: {name} failed ({code})", file=sys.stderr)
            return code
    return 0


def check(manifest):
    """The disagreements between the manifest and `assets/`, as lines to print."""
    targets = manifest["targets"]
    covered = manifest.get("covered", {}).get("folders", [])
    folders = sorted({o.split("*")[0].rsplit("/", 1)[0] for t in targets.values() for o in t["outputs"]} | set(covered))
    files = set(tracked_files(folders))
    problems = []
    owners = {}
    for name in sorted(targets):
        target = targets[name]
        if not (SCRIPTS / target["script"]).is_file():
            problems.append(f"script missing: {name} (tools/assetgen/{target['script']})")
        found = claims(target, files)
        for path in found:
            owners.setdefault(path, []).append(name)
        for pattern in target["outputs"]:
            if not is_glob(pattern) and pattern not in files:
                problems.append(f"listed but missing: {pattern} ({name})")
            elif is_glob(pattern) and not any(match(f, pattern) for f in files):
                problems.append(f"pattern matches nothing: {pattern} ({name})")
        if target["outputs"] and not found:
            problems.append(f"target without output: {name}")
    for path, names in sorted(owners.items()):
        if len(names) > 1:
            problems.append(f"written by several targets: {path} ({', '.join(names)})")
    allowed = manifest.get("covered", {}).get("by_hand", {})
    for path in sorted(files):
        if any(path == folder or path.startswith(folder.rstrip("/") + "/") for folder in covered):
            if path not in owners and not any(match(path, p) for p in allowed):
                problems.append(f"no generator: {path}")
    return problems


def cmd_check(manifest, args):
    problems = check(manifest)
    for line in problems:
        print(line)
    kinds = {}
    for line in problems:
        kinds[line.split(":")[0]] = kinds.get(line.split(":")[0], 0) + 1
    summary = ", ".join(f"{n} {kind}" for kind, n in sorted(kinds.items())) or "nothing to report"
    sys.stdout.flush()
    print(f"assetgen check: {len(manifest['targets'])} targets; {summary}", file=sys.stderr)
    return 1 if problems else 0


def cmd_audio_lint(manifest, args):
    return subprocess.run([sys.executable, str(SCRIPTS / "audio_lint.py"), *args.args], cwd=ROOT).returncode


def cmd_sound_master(manifest, args):
    sys.path.insert(0, str(SCRIPTS))
    import numpy as np
    from sound_master import SR, family_of, master

    if args.family:
        print(family_of(args.name))
        return 0
    if not args.input:
        sys.exit("assetgen sound-master: NAME INPUT [OUTPUT], or NAME --family")
    source = Path(args.input).read_bytes()
    probe = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "a:0", "-show_entries", "stream=channels", "-of", "csv=p=0", "-"],
        input=source, capture_output=True, check=True,
    )
    channels = int(probe.stdout.decode().strip())
    raw = subprocess.run(
        ["ffmpeg", "-loglevel", "error", "-nostdin", "-i", "-", "-ar", str(SR), "-f", "f32le", "-"],
        input=source, capture_output=True, check=True,
    ).stdout
    x = np.frombuffer(raw, dtype=np.float32).reshape(-1, channels).T
    y = master(args.name, x if channels > 1 else x[0])
    y = np.atleast_2d(np.clip(y, -1, 1)).T.astype(np.float32)
    output = Path(args.output) if args.output else ROOT / "assets" / "sounds" / f"{args.name}.ogg"
    subprocess.run(
        ["ffmpeg", "-y", "-loglevel", "error", "-f", "f32le", "-ar", str(SR), "-ac", str(channels), "-i", "-",
         "-c:a", "libvorbis", "-q:a", "5", str(output)],
        input=y.tobytes(), check=True,
    )
    print(output)
    return 0


def parser():
    top = argparse.ArgumentParser(prog="assetgen", description=__doc__.split("\n\n")[0])
    sub = top.add_subparsers(dest="command", required=True)
    p = sub.add_parser("list", help="the targets and the files they write")
    p.add_argument("--kind", help="only the targets of this kind (texture, sound, music, model, font, icon)")
    p.set_defaults(func=cmd_list)
    p = sub.add_parser("run", help="run the generators of TARGET...")
    p.add_argument("targets", nargs="+", metavar="TARGET")
    p.set_defaults(func=cmd_run)
    p = sub.add_parser("check", help="compare the manifest with assets/, without running anything")
    p.set_defaults(func=cmd_check)
    p = sub.add_parser("audio-lint", help="check the sounds and the music (audio_lint.py)", add_help=False)
    p.set_defaults(func=cmd_audio_lint)
    p = sub.add_parser("sound-master", help="master an audio file as the generated sounds are")
    p.add_argument("name", help="its name under assets/sounds/ without extension, or music/<piece>")
    p.add_argument("input", nargs="?", help="any audio file ffmpeg reads")
    p.add_argument("output", nargs="?", help="default: assets/sounds/NAME.ogg")
    p.add_argument("--family", action="store_true", help="only print the family of NAME")
    p.set_defaults(func=cmd_sound_master)
    return top


def main(argv=None):
    argv = list(sys.argv[1:] if argv is None else argv)
    # What follows `--` (run) or the subcommand (audio-lint) goes to the scripts untouched
    passthrough = []
    if "--" in argv:
        at = argv.index("--")
        argv, passthrough = argv[:at], argv[at + 1:]
    if argv[:1] == ["audio-lint"]:
        argv, passthrough = argv[:1], argv[1:] + passthrough
    args = parser().parse_args(argv)
    args.args = passthrough
    sys.exit(args.func(load_manifest(), args))


if __name__ == "__main__":
    main()
