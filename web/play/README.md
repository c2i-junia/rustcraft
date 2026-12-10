# Rustcraft in a browser

The game's client built for `wasm32-unknown-unknown` and drawn with WebGPU in a page, to be
served at <https://rustcraft.dev/play>. It is the multiplayer client only: it joins servers and
logs in with a hub account. No solo world: a page cannot run the server.

## Architecture

- `crates/web`: the binary of the page. On wasm32 it takes the asset pack the page fetched,
  installs it (`shared::web_files::install`), sets a panic hook that shows the panic over the
  page, then runs `client::run()`. Built for the desktop, it only says to build it with
  `tools/dev/web-build.sh`.
- The same crates as the desktop game, with `cfg(target_arch = "wasm32")` where a page differs.
  `client::web::IS_WEB` (`cfg!(target_arch = "wasm32")`) is the one flag the rest of the code
  reads, for instance to leave out of the menus what a page cannot do.
- `web_time` stands for `std::time` in `client` and `shared` (`Instant::now` panics in a page):
  the same types on the desktop. The times of files stay `std::time::SystemTime`.
- **The asset pack.** Every data file the client reads, through Bevy's asset server (textures,
  sounds, music, models, fonts) or itself (content, languages, Codex, theme, experiences, the
  listings of the textures, the packs' `pack.toml`), is in one file, `assets-<hash>.pack`, which
  `tools/dev/web-pack.py` writes from `assets/` and whose format `crates/rc_core/src/web_files/pack.rs`
  describes (an index, then the bytes). Its paths are those under `assets/`. Left out: the mods'
  sources and builds, the packs of the official network (`games/`, beside `assets/`: their mods
  run on the servers, and the client reads them only for the bench), the icons and the credits
  (in the binary).
- In the page, `shared::web_files` (`read`, `read_to_string`, `read_dir`, `is_file`, `is_dir`)
  reads the pack instead of the file system, and `client::web::PackAssetReader` is Bevy's
  default asset source. The game's assets folder there is the pack's root, the empty path: the
  paths the game builds from it are those of the pack (`graphics/title.png`). On the desktop
  nothing changes.
- **The page** (`web/play/index.html`, no dependency): a full-page canvas `#rustcraft`; a
  loading screen that fetches the module and the pack side by side, with their progress,
  compiles the module while it downloads, then hands the pack over in `globalThis.rustcraftPack`
  and starts the game; the game calls `rustcraftReady()` after its first frames, and the screen
  goes. Before anything, it checks WebGPU (`navigator.gpu`, `requestAdapter`) and says which
  browsers work when it is missing. A panic calls `rustcraftFatal(message)`, which shows an
  error card. It logs each WGSL module the browser refuses, with the lines around the error, as
  `WGSL error`.
- **The game folder** is the empty path in a page (`client::web::game_folder`), and its files
  are entries of the page's `localStorage` under their path, `rustcraft:<path>`
  (`client/src/storage.rs`): the settings (`video.ron`, `audio.ron`, `view.ron`,
  `interface.ron`), the key bindings and key names, the name, the skin, the item browser's
  bookmarks, the server list (`servers.ron`) and the account (`account.ron`: the hub, the
  session token, the device key and its certificate). On the desktop the same functions are
  `std::fs`. A file never saved is `NotFound`, a storage the browser refuses is an error: both
  give the defaults, as a missing or broken file does. The game asks once to keep the storage
  for good (`navigator.storage.persist()`). Nothing else is kept: no worlds, no chunk cache, no
  performance report, no telemetry, no imported skin.
- **The hub's calls** (`client/src/account/hub.rs`): each method of `HubClient` describes its
  call (`HubCall`: method, path, session, JSON body, timeout), which goes once awaited. On the
  desktop it goes through ureq on a thread (`InFlight::spawn_async` runs the future with
  `block_on`; `wait` blocks); in a page through `fetch` (`wasm-bindgen-futures`), on the page's
  event loop, from its origin, which the hub lets call the game's routes (`hub/README.md`, "The
  browser game"). The answers become the same `HubError`s: a failed or refused request, or one
  past its time (`AbortSignal.timeout`), is `Unreachable`. The hub is `--hub`, by default
  `https://hub.rustcraft.dev`, as on the desktop: `#--hub http://127.0.0.1:8080` for a local
  one.
- **Shaders.** WebGPU (Tint in Chrome) refuses derivatives (`fwidth`, `dpdx`, `dpdy`) and
  implicit-derivative sampling (`textureSample`, `textureSampleBias`) in non-uniform control
  flow, which naga lets pass on the desktop: take them at the top of the fragment shader, before
  any branch or early return that depends on a varying, a storage buffer or a texture. In a
  page, a pipeline the browser refuses is logged and left out (`RenderErrorPolicy::Ignore`),
  not the end of the game.
- **The network.** A page has no UDP, no DNS and no threads. It speaks the same netcode to the
  same servers through the hub's WebSocket gateway (`hub/README.md`, "The browser game"):
  `client/src/network/web/` opens `ws(s)://<hub>/v1/gateway?to=<host:port>`, sends the
  account's session first, then one binary message per datagram, and runs renetcode's
  `NetcodeClient` over it (`WebClientTransport`, the resource the desktop's
  `NetcodeClientTransport` is; `network::transport` picks one). `to` is the server as it was
  typed or as the hub gave it, never resolved. The gateway's refusals end the session with their
  own card (`GatewayRefusal`: not allowed from a browser, session expired, too busy). A friend's
  world goes to the relay through the gateway, each packet framed with the guest token
  (`network::gateway`); a token is good for one connection, so Try again asks the hub for
  another. The status of a server (players, ping) is asked on its status port through the
  gateway too, or shown as "No status" when the gateway does not carry it. What ran on threads
  runs on the page's event loop (`InFlight::spawn_async`, `wasm_bindgen_futures`), and the
  connection is pumped by a timer while the tab is hidden, where frames stop.
- **The page around the game** (`client/src/web/page.rs`, `web/play/index.html`): a click on
  the canvas takes the pointer lock the game wants (the browser grants one only on a click) and
  is not a hit; a lock ended by the browser (Escape) opens the Game menu, and the Escape that
  ended it does not close the menu again; leaving the tab or the window lets go of the keys and
  buttons held; F11 and the Fullscreen setting use the Fullscreen API, and a page starts out of
  it; closing or reloading the tab in a world asks first, then tells the server the player left
  (`pagehide`), which would otherwise hold the player's name for its timeout. The page resumes
  the game's `AudioContext`, which a browser starts suspended, at the first click or key. On a
  version mismatch, the card offers to reload the page.
- **Smooth frames.** Bevy's task pools have no thread in a page: a task runs at once, inside the
  frame. The work done beside the frames (chunk meshes, the climate, the clouds) goes to
  `client/src/frame_work.rs`, which runs it for a slice of each frame (5 ms, 50 ms while the
  world loads). The page gives the WebGPU device a frozen copy of its limits and features:
  wgpu reads them from the page at each `Device::limits()`, which Bevy calls at each draw. A
  page starts with lighter video settings than the desktop (`VideoSettings::web`: render
  distance 8, Fast clouds, no shadows, Low shaders). The block textures fit the GPU's texture
  array layers (`max_texture_array_layers`), the animated ones losing their frames first.
- The build: `CARGO_RESOLVER_FEATURE_UNIFICATION=selected` (the server's features do not build
  for a browser), `--cfg getrandom_backend="wasm_js"`, the `webgpu` feature of Bevy, and the
  wasm-bindgen CLI of the version of the `wasm-bindgen` crate in `Cargo.lock`
  (`cargo install wasm-bindgen-cli --version <it> --locked`).

## Build, run, test

    rustup target add wasm32-unknown-unknown       # once
    just web                 # tools/dev/web-build.sh, then serves target/web-site on 127.0.0.1
    just web --release       # a release build
    just web --dist          # the build of rustcraft.dev/play ("Deploy"): slow
    just web-check           # cargo check for wasm32: what `just prepush` and the CI run

`tools/dev/web-build.sh [--release | --dist] [--out DIR]` writes a site folder (default
`target/web-site/`): `index.html`, the module `rustcraft-<hash>.wasm` with its glue
`rustcraft-<hash>.js`, the pack `assets-<hash>.pack`, and the icon and pictures of the page. Its
links are relative: serve the folder under any path (`/play/`). The hashed files can be cached
for good; `index.html` must not be.

`--dist` makes the build that rustcraft.dev serves, as the CI does ("Deploy"): the `web-release`
profile of `Cargo.toml` (the release's, with thin LTO, stripped of the names of its functions;
a fat LTO in one codegen unit saved 1 MB of brotli but needed more memory than the CI's runner
has), the module optimized
again by binaryen's `wasm-opt -O2`, and a brotli (`-q 11`) and a gzip (`-9`) copy of the module,
its glue and the pack beside them, which Caddy serves. It needs `wasm-opt` (binaryen 134, which
the CI installs) and `brotli`, and time: 66 min from nothing on 4 jobs, about 40 of them for the
game's crate and its link, then 4 min for the rest. Measured on 2026-12-10, with the fat LTO:

| File                       | Built   | Brotli  | Gzip    |
| -------------------------- | ------- | ------- | ------- |
| `rustcraft-<hash>.wasm`    | 85.0 MB | 12.2 MB | 21.0 MB |
| `assets-<hash>.pack`       | 36.5 MB | 15.4 MB | 17.3 MB |
| `rustcraft-<hash>.js`      | 190 kB  | 23 kB   | 28 kB   |

A browser downloads 27.7 MB of the page, the first time, where the `play` build's module alone is
201 MB. `wasm-opt -O2` takes the module from 90 to 85 MB and its frames in the menu from 3.9 to
3.7 ms in Chrome, for 0.2 MB more with brotli; `-Os` made it 82 MB, no faster and no smaller
once compressed (`tools/dev/web-build.sh`).

`tools/dev/web-serve.py [SITE]` serves a site on 127.0.0.1 (a secure context, as WebGPU needs).
Open it in Chrome; on Linux with NVIDIA, start Chrome with
`--enable-unsafe-webgpu --enable-features=Vulkan`. The game's arguments go after the `#` of the
address: `http://127.0.0.1:PORT/#--hub http://127.0.0.1:8080`.

To check a build in Chrome on the real GPU, headless, as an agent does:

    just web-chrome 40
    # = tools/dev/headless.sh 70 python3 tools/dev/web-chrome.py --seconds 40

It serves `target/web-site`, opens it in a headed Chrome inside the headless gamescope of
`tools/dev/headless.sh`, takes screenshots, and writes them, the console and a summary to
`target/web-chrome/run-*`; it exits with 1 on a panic, a WGSL error, a failed request or no
WebGPU. `tools/dev/web-chrome.py --help` lists its clicks, keys and evaluations. With
`--headless`, Chrome's own headless mode, the page gets SwiftShader, a software GPU.

## Deploy

<https://rustcraft.dev/play/> is served by Caddy on the machine of the official server, from
`/srv/rustcraft-play/current`. The machine never compiles the page, which would take its memory
from the live servers: the CI builds it, and the machine installs the build that speaks its
official server's protocol, since a page of another `PROTOCOL_HASH` cannot join it
(`crates/protocol/changes/README.md`).

1. **Build.** The workflow Web (`.github/workflows/web.yml`) runs at each push of `main` that
   changes the client, the crates it builds with, `assets/`, `web/play/` or the web scripts,
   and by hand. It runs `tools/dev/web-build.sh --dist`, then writes the site's `version.json`:
   `commit`, `protocol_id` and `protocol_hash` (`cargo xtask protocol --print`), `commit_time`
   and `built_at`.
2. **Publish.** Its job `publish` uploads `rustcraft-web-<hash>-<commit>.tar.gz` and
   `rustcraft-web-<hash>.json` (the `version.json`, with the archive's name, size and SHA-256)
   to the release `web-builds` of the repository, a pre-release that is not a version of the
   game. `<hash>` is the `PROTOCOL_HASH` without its `0x`: the JSON of a protocol names the
   newest build of it, for the last 10 protocols. Anyone downloads them without a token, so
   nothing is set up in GitHub. A run on another branch publishes nothing; its site is an
   artifact of the run.
3. **Install.** On the machine, `rustcraft-web-update.timer` runs
   `deploy/systemd/rustcraft-web-update.sh` every 2 minutes. It counts the protocol of the
   running server from the `crates/protocol/changes/` of the commit in
   `/var/lib/rustcraft-update/built` (the checkout of the updater), reads
   `rustcraft-web-<that hash>.json`, and when it names another commit than the one installed,
   downloads the archive, checks its size, its SHA-256 and its `version.json`, unpacks it to
   `/srv/rustcraft-play/releases/<commit>/` and switches the link `current` to it in one
   rename. It keeps the newest 3 releases. So a change of the client alone is online a few
   minutes after its build; a change of the protocol waits for the server's update, then the
   page follows within 2 minutes; and a rollback of the server takes the page back to a build of
   its protocol, published or kept. A page already open stays the one it loaded until it is
   reloaded. Each decision is written once to `/srv/rustcraft-play/update.log` and the journal.
4. **Serve.** Caddy serves the `.br` and `.gz` copies the build made of the module, its glue and
   the pack, keeps those hashed files for good in browsers, and has `index.html`,
   `version.json` and the pictures asked again at each visit (a 304 when unchanged).

### Install it on the machine

As root, the hub's updater installed (`hub/README.md`, "Updates from the game"), its checkout
holding this commit:

```sh
cd /srv/rustcraft-hub
install -d -m 755 /srv/rustcraft-play
install -m 755 deploy/systemd/rustcraft-web-update.sh /usr/local/sbin/
install -m 644 deploy/systemd/rustcraft-web-update.service deploy/systemd/rustcraft-web-update.timer /etc/systemd/system/
systemctl daemon-reload
rustcraft-web-update.sh --dry-run        # what it would install, writing nothing
systemctl enable --now rustcraft-web-update.timer
journalctl -u rustcraft-web-update -n 20
```

It reads `REPO`, `STATE` and its own `WEB_ROOT`, `WEB_SOURCE` and `WEB_KEEP` from
`/etc/default/rustcraft-update` (the script's header). The updaters do not install it: after a
change of it, install it again as above.

Then Caddy (2.6, from apt). The block of `rustcraft.dev` takes the game at `/play/` in a
`handle` of its own, beside the site's (`web/site`), which stays as it was:

```caddy
rustcraft.dev {
	# The browser game (web/play/README.md, "Deploy"): the release of the official server's
	# protocol, which rustcraft-web-update.sh links as /srv/rustcraft-play/current
	redir /play /play/ permanent
	handle_path /play/* {
		root * /srv/rustcraft-play/current
		# The module, its glue and the pack are named after their bytes: kept for good. The
		# rest, index.html and version.json first, is asked again each time (a 304 if unchanged)
		@hashed path_regexp -[0-9a-f]{16}\.(js|wasm|pack)$
		header @hashed Cache-Control "public, max-age=31536000, immutable"
		@named not path_regexp -[0-9a-f]{16}\.(js|wasm|pack)$
		header @named Cache-Control no-cache
		# a browser compiles the module while it downloads only when it is served as such; the
		# pack is bytes (the machine's MIME table would name it a Java archive)
		@wasm path *.wasm
		header @wasm Content-Type application/wasm
		@pack path *.pack
		header @pack Content-Type application/octet-stream
		# the copies the CI compressed (.br, .gz) for the big files, on the fly for the small ones
		encode zstd gzip
		file_server {
			precompressed br gzip
		}
	}
	handle {
		root * /srv/rustcraft/web/site/build
		encode zstd gzip
		@immutable path /_app/immutable/*
		header @immutable Cache-Control "public, max-age=31536000, immutable"
		file_server
	}
}
```

The game also reads the hub's updates (`GET /v1/update`), which Caddy serves from the updater's
file (`hub/README.md`, "8. Caddy"): that `handle` of `hub.rustcraft.dev` gives the page's
origin the right to read it, while the hub answers the preflight, as for its other routes:

```caddy
	handle @update_status {
		root * /var/lib/rustcraft-update
		rewrite * /status.json
		header Cache-Control no-store
		header Access-Control-Allow-Origin https://rustcraft.dev
		file_server
	}
```

```sh
caddy validate --config /etc/caddy/Caddyfile && systemctl reload caddy
```

### Check it

```sh
curl -sI https://rustcraft.dev/play | grep -i '^location'      # /play/
curl -sI https://rustcraft.dev/play/ | grep -iE '^(HTTP|cache-control)'
curl -s https://rustcraft.dev/play/version.json; echo          # the commit and the protocol
curl -s https://hub.rustcraft.dev/.well-known/rustcraft-hub; echo   # the same protocol_id
wasm=$(curl -s https://rustcraft.dev/play/ | grep -o 'rustcraft-[0-9a-f]\{16\}\.wasm' | head -n 1)
curl -sI -H 'Accept-Encoding: br, gzip' "https://rustcraft.dev/play/$wasm" | grep -iE '^(content-|cache-control)'
curl -sI -H 'Origin: https://rustcraft.dev' https://hub.rustcraft.dev/v1/update | grep -i '^access-control'
tail -n 5 /srv/rustcraft-play/update.log; readlink /srv/rustcraft-play/current
```

The module must come as `application/wasm` with `Content-Encoding: br` and `immutable`, the page
with `no-cache`.

### Roll back

Pause the timer's installs, then point `current` at a release that `releases/` kept (newest
first in `ls -t`), of the official server's protocol (its `version.json`):

```sh
touch /srv/rustcraft-play/paused
ls -t /srv/rustcraft-play/releases/
cat /srv/rustcraft-play/releases/<commit>/version.json; echo
ln -sfn releases/<commit> /srv/rustcraft-play/.current.new
mv -T /srv/rustcraft-play/.current.new /srv/rustcraft-play/current
```

`rm /srv/rustcraft-play/paused` gives the page back to the timer, which installs the newest build
of the server's protocol again at its next run.

## Not in the browser

- Solo worlds, the bench, and anything that runs a server on this computer: the menus leave
  them out (`IS_WEB`), with Quit (a page cannot quit) and the settings a page cannot honour
  (vertical sync, the performance report, which writes a file, and telemetry, which sends
  files from a thread). Opening a world to friends needs a solo world. The skins screen does
  not say to drop a PNG on the window: a file dropped on a page has no path.
- WebGL2: WebGPU only (the chunks read storage buffers in their vertex shader).
- A GPU whose texture arrays hold 256 layers only, the least WebGPU promises (most desktop GPUs
  hold 2048): the block textures past the 256th are drawn as a missing texture. They would need
  a second array, or several textures to a layer.
