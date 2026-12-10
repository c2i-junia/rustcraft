---
kind: feature
area: web
---
The game starts in a browser page, for now up to its main menu: `just web` builds the page (`tools/dev/web-build.sh`, for a WebGPU browser such as Chrome or Edge) and serves it on this machine. The page downloads the game and its assets as two files with a progress bar, says which browsers can run it when WebGPU is missing, and shows the error when the game stops. It keeps what the player saves in the page's storage, which a reload gives back: the settings (every tab), the key bindings, the name, the skin, the item browser's bookmarks, the server list and the account. It is the multiplayer client only: no Singleplayer, Mini-game bench, Quit, vertical sync, performance reports or chunk cache there, a PNG cannot be dropped on it to import a skin, and joining a server comes in a later step. Not yet put online.
