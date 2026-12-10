#!/usr/bin/env python3
"""Opens the web build in Chrome, records its console, takes screenshots, and says what went wrong.

    tools/dev/headless.sh 120 tools/dev/web-chrome.py [options]   # the real GPU (WebGPU)
    tools/dev/web-chrome.py --headless [options]                  # no GPU: SwiftShader

Serves the site (default target/web-site, made by tools/dev/web-build.sh) on a free port of
127.0.0.1, opens it in Chrome driven over the DevTools protocol (a pipe: no Python module
needed), and keeps it open SECONDS, taking a screenshot at each time of --shots, clicking,
pressing keys and evaluating JavaScript at given times. Writes, under the prefix --out:

    PREFIX-console.txt   the console, the exceptions, the failed requests, the evaluations
    PREFIX-NNNs.png      the screenshot taken at NNN seconds
    PREFIX-summary.txt   the GPU, the requests, and the problems found
    PREFIX-chrome.log    Chrome's own output

and exits with 1 when the page had a problem: a panic or the error card, a WGSL error, a failed
request (ERR_INSUFFICIENT_RESOURCES and the like), an uncaught exception, or no WebGPU.

A headed Chrome inside the headless gamescope of tools/dev/headless.sh gets the real GPU; Chrome's
own --headless mode gets SwiftShader only, a software GPU, which is enough for the page but
slow, and not what players have.

Options:
  --site DIR          the site folder to serve (default target/web-site)
  --url URL           open URL instead of serving a site
  --hash ARGS         the game's arguments, after the # of the address ("--hub http://...")
  --seconds N         how long the page stays open (default 40)
  --shots T,T,...     when to take screenshots, in seconds (default 10,20,35)
  --out PREFIX        where the files go (default target/web-chrome/run)
  --click X,Y@T       a left click at X,Y (CSS pixels) at T seconds; repeatable
  --key KEY@T         a key at T: Enter, Escape, Tab, Backspace, ArrowUp..., F1..F12, or a
                      character; repeatable
  --keydown KEY@T     presses KEY at T and holds it, until a --keyup KEY@T (walking: --keydown
                      w@20 --keyup w@22); repeatable
  --type TEXT@T       types TEXT at T, a key press per character; repeatable
  --eval JS@T         evaluates JS at T (awaited, as after a click) and logs its value;
                      repeatable
  --size WxH          the size of the page (default 1280x720)
  --headless          Chrome's own headless mode (SwiftShader)
  --chrome PATH       the browser (default: $CHROME, else google-chrome-stable, chromium)
"""

import base64
import functools
import http.server
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# The flags of a headed Chrome under gamescope (X11 through Xwayland) on the real GPU
GPU_FLAGS = [
    "--enable-unsafe-webgpu",
    "--enable-features=Vulkan",
    "--ignore-gpu-blocklist",
    "--ozone-platform=x11",
]
HEADLESS_FLAGS = ["--headless=new", "--enable-unsafe-webgpu"]

# What makes a run fail, in a line of the console
PROBLEMS = [
    ("panic", re.compile(r"panicked at|Rustcraft stopped")),
    ("wgsl", re.compile(r"WGSL error|Invalid ShaderModule")),
    ("insufficient-resources", re.compile(r"ERR_INSUFFICIENT_RESOURCES")),
    ("request-failed", re.compile(r"REQUEST FAILED|status of [45]\d\d")),
    ("exception", re.compile(r"EXCEPTION")),
    ("render-error", re.compile(r"Caught rendering error")),
]

# The keys --key knows by name: (DOM key, DOM code, Windows virtual key code, text typed)
KEYS = {
    "Enter": ("Enter", "Enter", 13, "\r"), "Escape": ("Escape", "Escape", 27, ""),
    "Tab": ("Tab", "Tab", 9, ""), "Backspace": ("Backspace", "Backspace", 8, ""),
    "Space": (" ", "Space", 32, " "), "ArrowUp": ("ArrowUp", "ArrowUp", 38, ""),
    "ArrowDown": ("ArrowDown", "ArrowDown", 40, ""), "ArrowLeft": ("ArrowLeft", "ArrowLeft", 37, ""),
    "ArrowRight": ("ArrowRight", "ArrowRight", 39, ""),
    **{f"F{n}": (f"F{n}", f"F{n}", 111 + n, "") for n in range(1, 13)},
}


def parse_args(argv):
    opts = {
        "site": ROOT / "target/web-site", "url": None, "hash": "", "seconds": 40.0,
        "shots": [10.0, 20.0, 35.0], "out": ROOT / "target/web-chrome/run", "actions": [],
        "size": (1280, 720), "headless": False, "chrome": None,
    }
    i = 0

    def value():
        nonlocal i
        i += 1
        if i >= len(argv):
            sys.exit(f"web-chrome: {argv[i - 1]} needs a value")
        return argv[i]

    def timed(text):
        what, _, at = text.rpartition("@")
        return what, float(at)

    while i < len(argv):
        arg = argv[i]
        if arg in ("-h", "--help"):
            print(__doc__)
            sys.exit(0)
        elif arg == "--site":
            opts["site"] = Path(value())
        elif arg == "--url":
            opts["url"] = value()
        elif arg == "--hash":
            opts["hash"] = value()
        elif arg == "--seconds":
            opts["seconds"] = float(value())
        elif arg == "--shots":
            opts["shots"] = [float(t) for t in value().split(",") if t]
        elif arg == "--out":
            opts["out"] = Path(value())
        elif arg in ("--click", "--key", "--keydown", "--keyup", "--type", "--eval"):
            what, at = timed(value())
            opts["actions"].append((at, arg[2:], what))
        elif arg == "--size":
            w, h = value().lower().split("x")
            opts["size"] = (int(w), int(h))
        elif arg == "--headless":
            opts["headless"] = True
        elif arg == "--chrome":
            opts["chrome"] = value()
        else:
            sys.exit(f"web-chrome: unknown argument {arg} (--help)")
        i += 1
    return opts


def serve(site: Path, log):
    """Serves `site` on a free port of 127.0.0.1, from a thread; returns the server."""
    if not (site / "index.html").is_file():
        sys.exit(f"web-chrome: {site}/index.html is missing: run tools/dev/web-build.sh first")

    class Handler(http.server.SimpleHTTPRequestHandler):
        extensions_map = {
            **http.server.SimpleHTTPRequestHandler.extensions_map,
            ".wasm": "application/wasm",
            ".pack": "application/octet-stream",
            ".js": "text/javascript",
        }

        def log_message(self, fmt, *args):
            log.write(f"http: {fmt % args}\n")

    server = http.server.ThreadingHTTPServer(
        ("127.0.0.1", 0), functools.partial(Handler, directory=str(site)))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


class Chrome:
    """Chrome driven over the DevTools protocol on a pipe (--remote-debugging-pipe)."""

    def __init__(self, binary, flags, size, profile, log):
        to_chrome_r, self.to_chrome = os.pipe()
        self.from_chrome, from_chrome_w = os.pipe()
        args = [
            binary, *flags, "--remote-debugging-pipe", f"--user-data-dir={profile}",
            f"--window-size={size[0]},{size[1]}", "--no-first-run", "--no-default-browser-check",
            "--disable-infobars", "--mute-audio", "--autoplay-policy=no-user-gesture-required",
            "about:blank",
        ]
        # Chrome reads the commands on its fd 3 and writes on its fd 4
        self.proc = subprocess.Popen(
            ["bash", "-c", f'exec "$0" "$@" 3<&{to_chrome_r} 4>&{from_chrome_w}', *args],
            pass_fds=(to_chrome_r, from_chrome_w), stdout=log, stderr=log,
            start_new_session=True)
        os.close(to_chrome_r)
        os.close(from_chrome_w)
        self.next_id = 0
        self.replies = {}
        self.events = []
        self.lock = threading.Condition()
        self.session = None
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        buffer = b""
        while True:
            try:
                chunk = os.read(self.from_chrome, 1 << 20)
            except OSError:
                chunk = b""
            if not chunk:
                with self.lock:
                    self.lock.notify_all()
                return
            buffer += chunk
            while b"\0" in buffer:
                raw, buffer = buffer.split(b"\0", 1)
                message = json.loads(raw)
                with self.lock:
                    if "id" in message:
                        self.replies[message["id"]] = message
                    else:
                        self.events.append(message)
                    self.lock.notify_all()

    def call(self, method, params=None, session=True, timeout=60):
        with self.lock:
            self.next_id += 1
            mid = self.next_id
        message = {"id": mid, "method": method, "params": params or {}}
        if session and self.session:
            message["sessionId"] = self.session
        os.write(self.to_chrome, json.dumps(message).encode() + b"\0")
        end = time.time() + timeout
        with self.lock:
            while mid not in self.replies:
                left = end - time.time()
                if left <= 0 or self.proc.poll() is not None:
                    return {"error": {"message": f"{method}: no answer"}}
                self.lock.wait(min(left, 0.5))
            return self.replies.pop(mid)

    def take_events(self):
        with self.lock:
            events, self.events = self.events, []
        return events

    def stop(self):
        try:
            os.killpg(self.proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        self.proc.wait()


def key_events(key):
    """The events of a press and a release of `key`: a name of KEYS, or a character."""
    if key in KEYS:
        dom_key, code, vk, text = KEYS[key]
    else:
        upper = key.upper()
        code = f"Key{upper}" if upper.isalpha() else (f"Digit{key}" if key.isdigit() else "")
        code = "Space" if key == " " else code
        dom_key, vk, text = key, ord(upper), key
    down = {"type": "keyDown" if text else "rawKeyDown", "key": dom_key, "code": code,
            "windowsVirtualKeyCode": vk, "text": text}
    up = {"type": "keyUp", "key": dom_key, "code": code, "windowsVirtualKeyCode": vk}
    return [down, up]


def main():
    opts = parse_args(sys.argv[1:])
    out = opts["out"]
    out.parent.mkdir(parents=True, exist_ok=True)
    for old in out.parent.glob(f"{out.name}-*"):
        if old.is_file():
            old.unlink()
    console = open(f"{out}-console.txt", "w")
    chrome_log = open(f"{out}-chrome.log", "w")
    binary = opts["chrome"] or os.environ.get("CHROME") or next(
        (b for b in ("google-chrome-stable", "google-chrome", "chromium") if shutil.which(b)), None)
    if not binary:
        sys.exit("web-chrome: no Chrome found (--chrome PATH)")

    server = None
    if opts["url"]:
        url = opts["url"]
    else:
        server = serve(opts["site"], chrome_log)
        url = f"http://127.0.0.1:{server.server_address[1]}/"
    if opts["hash"]:
        url += "#" + urllib.parse.quote(opts["hash"], safe="-:/.=")
    flags = HEADLESS_FLAGS if opts["headless"] else GPU_FLAGS
    flags = flags + os.environ.get("CHROME_FLAGS", "").split()

    t0 = time.time()
    counts = {name: 0 for name, _ in PROBLEMS}
    requests = {"sent": 0, "failed": 0, "bytes": 0}
    shots = []
    gpu = None

    def log(line):
        stamp = f"[{time.time() - t0:7.2f}] "
        console.write(stamp + line.replace("\n", "\n" + " " * len(stamp)) + "\n")
        console.flush()
        if "Using exceptions for control flow" in line:
            return
        for name, pattern in PROBLEMS:
            if pattern.search(line):
                counts[name] += 1

    def drain(chrome):
        for event in chrome.take_events():
            method, p = event.get("method"), event.get("params", {})
            if method == "Runtime.consoleAPICalled":
                text = " ".join(
                    str(a.get("value", a.get("description", a.get("type", "")))) for a in p["args"])
                # Bevy's console lines carry CSS: drop the %c marks
                log(f"{p['type']}: {text.replace('%c', '')}")
            elif method == "Runtime.exceptionThrown":
                d = p["exceptionDetails"]
                log(f"EXCEPTION: {d.get('exception', {}).get('description', d.get('text'))}")
            elif method == "Log.entryAdded":
                e = p["entry"]
                log(f"log.{e['level']}: {e['text']} {e.get('url', '')}")
            elif method == "Network.requestWillBeSent":
                requests["sent"] += 1
            elif method == "Network.loadingFinished":
                requests["bytes"] += p.get("encodedDataLength", 0)
            elif method == "Network.loadingFailed":
                requests["failed"] += 1
                if not p.get("canceled"):
                    log(f"REQUEST FAILED: {p.get('errorText')} ({p.get('type')})")

    with tempfile.TemporaryDirectory(prefix="web-chrome-") as profile:
        chrome = Chrome(binary, flags, opts["size"], profile, chrome_log)
        try:
            target = chrome.call("Target.createTarget", {"url": "about:blank"}, session=False)
            if "error" in target:
                sys.exit(f"web-chrome: Chrome did not start: {target['error']} ({out}-chrome.log)")
            attached = chrome.call("Target.attachToTarget", {
                "targetId": target["result"]["targetId"], "flatten": True}, session=False)
            chrome.session = attached["result"]["sessionId"]
            for domain in ("Runtime.enable", "Log.enable", "Page.enable", "Network.enable"):
                chrome.call(domain)
            w, h = opts["size"]
            chrome.call("Emulation.setDeviceMetricsOverride",
                        {"width": w, "height": h, "deviceScaleFactor": 1, "mobile": False})
            t0 = time.time()
            log(f"(open {url})")
            chrome.call("Page.navigate", {"url": url})
            adapter = chrome.call("Runtime.evaluate", {
                "expression": "navigator.gpu ? navigator.gpu.requestAdapter().then(a => a ? "
                              "JSON.stringify({vendor: a.info.vendor, architecture: a.info.architecture, "
                              "description: a.info.description, layers: a.limits.maxTextureArrayLayers}) "
                              ": 'no adapter') : 'no navigator.gpu'",
                "awaitPromise": True, "returnByValue": True})
            gpu = adapter.get("result", {}).get("result", {}).get("value")
            log(f"(GPU {gpu})")
            pending = sorted([(t, "shot", None) for t in opts["shots"]] + opts["actions"],
                             key=lambda a: a[0])
            while time.time() - t0 < opts["seconds"] and chrome.proc.poll() is None:
                drain(chrome)
                now = time.time() - t0
                while pending and pending[0][0] <= now:
                    at, kind, what = pending.pop(0)
                    if kind == "shot":
                        r = chrome.call("Page.captureScreenshot", {"format": "png"})
                        if "result" in r:
                            path = f"{out}-{int(at):03d}s.png"
                            Path(path).write_bytes(base64.b64decode(r["result"]["data"]))
                            shots.append(path)
                            log(f"(screenshot {path})")
                        else:
                            log(f"(screenshot at {at}s failed: {r.get('error')})")
                    elif kind == "click":
                        x, y = (float(v) for v in what.split(","))
                        for typ in ("mouseMoved", "mousePressed", "mouseReleased"):
                            chrome.call("Input.dispatchMouseEvent", {
                                "type": typ, "x": x, "y": y, "button": "left", "clickCount": 1})
                            time.sleep(0.05)
                        log(f"(click {x},{y})")
                    elif kind == "key":
                        for event in key_events(what):
                            chrome.call("Input.dispatchKeyEvent", event)
                            time.sleep(0.03)
                        log(f"(key {what})")
                    elif kind in ("keydown", "keyup"):
                        down, up = key_events(what)
                        chrome.call("Input.dispatchKeyEvent", down if kind == "keydown" else up)
                        log(f"({kind} {what})")
                    elif kind == "type":
                        # a press per character: the game reads keys, not the page's input events
                        for character in what:
                            for event in key_events(character):
                                chrome.call("Input.dispatchKeyEvent", event)
                                time.sleep(0.02)
                        log(f"(type {what!r})")
                    elif kind == "eval":
                        r = chrome.call("Runtime.evaluate", {
                            "expression": what, "awaitPromise": True, "returnByValue": True,
                            # as a click would: window.open opens a tab, which hides the game's
                            "userGesture": True})
                        value = r.get("result", {}).get("result", {}).get("value")
                        log(f"EVAL {what} => {json.dumps(value)}")
                time.sleep(0.05)
            drain(chrome)
        finally:
            chrome.stop()
            if server:
                server.shutdown()

    no_webgpu = not gpu or gpu.startswith("no ")
    problems = {name: n for name, n in counts.items() if n}
    if no_webgpu:
        problems["no-webgpu"] = 1
    summary = [
        f"url: {url}",
        f"gpu: {gpu}",
        f"requests: {requests['sent']} sent, {requests['failed']} failed, "
        f"{requests['bytes'] / 1e6:.1f} MB received",
        f"console: {out}-console.txt",
        *[f"screenshot: {s}" for s in shots],
        "problems: " + (", ".join(f"{k} x{v}" for k, v in problems.items()) or "none"),
    ]
    Path(f"{out}-summary.txt").write_text("\n".join(summary) + "\n")
    print("\n".join(summary))
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
