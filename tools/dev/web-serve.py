#!/usr/bin/env python3
"""Serves the web build on this computer until Ctrl+C, and prints its address.

    tools/dev/web-serve.py [SITE] [--port PORT]

SITE is the site folder tools/dev/web-build.sh made (default target/web-site); the port, a free
one unless given. Only 127.0.0.1 listens: a page counts as secure there (WebGPU needs it), as it
does over HTTPS. `just web` builds the site, then runs this.
"""

import functools
import http.server
import sys
from pathlib import Path


def main() -> None:
    args = sys.argv[1:]
    port = 0
    if "--port" in args:
        at = args.index("--port")
        port = int(args[at + 1])
        del args[at:at + 2]
    if any(a.startswith("-") for a in args) or len(args) > 1:
        sys.exit(__doc__)
    root = Path(__file__).resolve().parents[2]
    site = Path(args[0] if args else root / "target/web-site")
    if not (site / "index.html").is_file():
        sys.exit(f"web-serve: {site}/index.html is missing: run tools/dev/web-build.sh first")

    class Handler(http.server.SimpleHTTPRequestHandler):
        extensions_map = {
            **http.server.SimpleHTTPRequestHandler.extensions_map,
            ".wasm": "application/wasm",
            ".pack": "application/octet-stream",
            ".js": "text/javascript",
        }

    server = http.server.ThreadingHTTPServer(
        ("127.0.0.1", port), functools.partial(Handler, directory=str(site)))
    print(f"web-serve: {site} on http://127.0.0.1:{server.server_address[1]}/ (Ctrl+C stops it)",
          flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
