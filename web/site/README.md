# rustcraft.dev

The project's website, built with SvelteKit and Bun. Every page is prerendered: the build is a
folder of static files that any web server can serve.

```sh
bun install
bun run dev        # http://localhost:5173, reloads on save
bun run check      # type-check
bun run build      # writes the site to build/
bun run preview    # serves build/ locally
```

To publish it, copy `build/` to the server and serve it as the root of `rustcraft.dev`.

`dev` and `build` first run `scripts/pictures.ts`, which copies the game's pictures the pages show
(the menu's panoramas, the creatures' portraits, the launcher's screenshots) into `static/game/`,
ignored by git. The pages read the rest of the repository when they are built: the release notes
(`docs/releases/`), the games of the network (`games/*/pack.toml`, `hub/network.example.toml`) and
the wiki's export of the game (`web/wiki/src/lib/data/game.json`).

## The code page

`/code/` shows the state of the codebase: lines by language and by folder, commits, lines added
and removed over the last day, week and month, and the history of each day. The page reads
`/codebase.json` each minute (`src/lib/codebase.ts`); that file is not part of the build.
`tools/dev/codebase_stats.py` writes it from any commit of a repository (with no argument, it
prints a summary of `HEAD`), and on the official machine `rustcraft-codebase.timer` runs it every
2 minutes on a mirror of `main` (`deploy/systemd/rustcraft-codebase.sh`).

To install it on the machine, as root:

```sh
cd /srv/rustcraft && git pull --ff-only   # the site's checkout, not the updaters' /srv/rustcraft-hub
install -m 755 deploy/systemd/rustcraft-codebase.sh /usr/local/sbin/
install -m 644 deploy/systemd/rustcraft-codebase.{service,timer} /etc/systemd/system/
install -d -m 755 /srv/rustcraft-codebase
systemctl daemon-reload && systemctl enable --now rustcraft-codebase.timer
```

and serve the file in the `rustcraft.dev` block of the Caddyfile, before its last `handle`:

```
handle /codebase.json {
	root * /srv/rustcraft-codebase
	header Cache-Control no-cache
	encode zstd gzip
	file_server
}
```

To look at the page locally: `python3 tools/dev/codebase_stats.py --json web/site/static/codebase.json`
(the file is ignored by git), then `bun run dev`.
