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
  `tools/dev/web-pack.py` writes from `assets/` and whose format `shared/src/web_files/pack.rs`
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
profile of `Cargo.toml` (the release's, with the whole program optimized at its link, `lto =
"fat"`, in one codegen unit, and stripped of the names of its functions), the module optimized
again by binaryen's `wasm-opt -O2`, and a brotli (`-q 11`) and a gzip (`-9`) copy of the module,
its glue and the pack beside them, which Caddy serves. It needs `wasm-opt` (binaryen 134, which
the CI installs) and `brotli`, and time: 66 min from nothing on 4 jobs, about 40 of them for the
game's crate and its link, then 4 min for the rest. Measured on 2026-12-10:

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

## Not in the browser

- Solo worlds, the bench, and anything that runs a server on this computer: the menus leave
  them out (`IS_WEB`), with Quit (a page cannot quit) and the settings a page cannot honour
  (vertical sync, the performance report, which writes a file, and telemetry, which sends
  files from a thread). Opening a world to friends needs a solo world. The skins screen does
  not say to drop a PNG on the window: a file dropped on a page has no path.
- WebGL2: WebGPU only (the chunks read storage buffers in their vertex shader).
- Not yet, left to the next lots: audio quirks, `wasm-opt` and compression, and the deploy to
  rustcraft.dev/play.
