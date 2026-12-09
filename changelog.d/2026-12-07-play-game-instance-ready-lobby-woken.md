---
kind: feature
area: official-network
---
/play of a game with no instance ready, and a lobby woken up, take seconds less: the hub now waits for the instance it starts and sends you there as soon as its server answers, where the lobby asked the hub again only every 2 seconds and the hub saw the new instance running only at its next check, every 5 seconds (a /play took 8 to 9 s for a server ready in about 2). Hub operators: a request for a place (POST /v1/network/queue, /v1/network/lobby) may now take up to 5 seconds while an instance starts, before it answers 202 as before; the monitor checks the starting worlds every second.
