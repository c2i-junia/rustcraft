#!/usr/bin/env python3
"""Serves the perf viewer (tools/perf-viewer/) on http://127.0.0.1 with the reports of the game
folders, and opens it in the browser.

    just perf-viewer                 # the reports of appdata/*/perf-reports
    just perf-viewer FOLDER...       # and those of other folders (a game folder or its perf-reports)

The page lists the reports at /reports.json (newest first) and reads one at /reports/<path>.
Only the folders given (and appdata's) are served, read only, on this machine alone.
"""

import json
import os
import sys
import webbrowser
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import unquote, urlparse

ROOT = Path(__file__).resolve().parent.parent
PAGE = ROOT / "tools" / "perf-viewer"
PORT = 8765


def report_folders(args):
    folders = sorted(ROOT.glob("appdata/*/perf-reports"))
    for arg in args:
        folder = Path(arg).expanduser().resolve()
        if (folder / "perf-reports").is_dir():
            folder = folder / "perf-reports"
        if folder.is_dir():
            folders.append(folder)
        else:
            print(f"perf-viewer: no folder {arg}", file=sys.stderr)
    return folders


def list_reports(folders):
    reports = []
    for i, folder in enumerate(folders):
        for path in folder.glob("*.json"):
            stat = path.stat()
            reports.append(
                {
                    "name": path.stem,
                    "folder": str(folder.parent.name if folder.name == "perf-reports" else folder),
                    "path": f"{i}/{path.name}",
                    "size": stat.st_size,
                    "mtime": stat.st_mtime,
                }
            )
    reports.sort(key=lambda r: r["mtime"], reverse=True)
    return reports


def handler(folders):
    class Handler(SimpleHTTPRequestHandler):
        def __init__(self, *a, **kw):
            super().__init__(*a, directory=str(PAGE), **kw)

        def log_message(self, *_):
            pass

        def send_json(self, body: bytes):
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            path = unquote(urlparse(self.path).path)
            if path == "/reports.json":
                return self.send_json(json.dumps(list_reports(folders)).encode())
            if path.startswith("/reports/"):
                index, _, name = path[len("/reports/") :].partition("/")
                # a report's file, by its folder's index and its name: nothing else is reachable
                if index.isdigit() and int(index) < len(folders) and name.endswith(".json") and "/" not in name:
                    file = folders[int(index)] / name
                    if file.is_file():
                        return self.send_json(file.read_bytes())
                return self.send_error(404)
            return super().do_GET()

    return Handler


def main():
    folders = report_folders(sys.argv[1:])
    for port in range(PORT, PORT + 20):
        try:
            server = ThreadingHTTPServer(("127.0.0.1", port), handler(folders))
            break
        except OSError:
            continue
    else:
        sys.exit("perf-viewer: no free port")
    url = f"http://127.0.0.1:{port}/"
    count = len(list_reports(folders))
    print(f"perf-viewer: {url} ({count} reports in {len(folders)} folders); Ctrl+C to stop")
    if not os.environ.get("PERF_VIEWER_NO_BROWSER"):
        webbrowser.open(url)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
