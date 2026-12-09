---
kind: fix
area: official-network
---
Joining the official server while its lobby wakes up no longer waits up to 2 seconds more: the hub answers the game's request for the lobby (GET /v1/network) as soon as the lobby it starts answers, where the game asked again every 2 seconds. Hub operators: that request may now take up to 5 seconds while a lobby starts.
