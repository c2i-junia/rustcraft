---
kind: feature
area: hub
---
Hub operators: the hub serves the browser game. The pages of `HUB_WEB_ORIGINS` (`https://rustcraft.dev` by default) may call the game's routes of the hub from their site (CORS, without credentials; never the web admin's routes). The game reaches the game servers through the hub's WebSocket gateway, `GET /v1/gateway?to=host:port`: after the player's session in its first message, it carries each message as one UDP datagram, and each answer back, to the worlds' ports at `HUB_REALM_HOST` and to the friend relay only, within limits (`HUB_GATEWAY_MAX_CONNECTIONS`, `HUB_GATEWAY_MAX_PER_IP`, `HUB_GATEWAY_IDLE_SECS`, `HUB_GATEWAY_UP_PACKETS`, `HUB_GATEWAY_UP_BYTES`). Its connections and bytes go into the metrics of each minute (migration 0040), and the web admin's Machine page tells what it carried today. No new port: the WebSocket comes through Caddy (`hub/README.md`, "The browser game").
