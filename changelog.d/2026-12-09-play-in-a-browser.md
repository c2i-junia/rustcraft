---
kind: feature
area: web
---
The game starts in a browser page, for now up to its main menu: `just web` builds the page (`tools/dev/web-build.sh`, for a WebGPU browser such as Chrome or Edge) and serves it on this machine. The page downloads the game and its assets as two files with a progress bar, says which browsers can run it when WebGPU is missing, and shows the error when the game stops. It is the multiplayer client only: no Singleplayer, Mini-game bench, Quit, vertical sync or performance reports there, and joining a server comes in a later step. Not yet put online.
