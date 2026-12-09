---
kind: feature
area: hub
---
The hub runs a relay for worlds opened from solo to friends, so that two players who can take no connection in (both on a phone's 4G) can play together: POST /v1/hosting gives the host a code (XXX-XXX, without 0, O, 1, I or L) and a token, POST /v1/hosting/join turns the code into a friend's token (4 friends a world, 10 wrong codes per address in 10 minutes), DELETE /v1/hosting ends it. The game's packets cross the relay unchanged on UDP 24000, behind a 17-byte header of the token and a kind (Data, Hello, Close); the relay forwards only for live tokens from the addresses it learnt, ends a session after 60 s without its host and forgets a silent friend after 60 s, and holds 50 sessions of 1 MiB/s at most, all in memory. HUB_RELAY_PUBLIC turns it on (HUB_RELAY_PORT, HUB_RELAY_MAX_SESSIONS); the hub's compose file publishes 24000/udp and the Docker firewall lets it in (RELAY_PORTS). The game's side comes next.
