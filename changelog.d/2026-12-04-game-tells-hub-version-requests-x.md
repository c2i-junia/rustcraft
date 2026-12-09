---
kind: feature
area: hub
---
The game tells the hub its version on each of its requests (X-Rustcraft-Game: its protocol, and its commit when the build knows it), and the hub keeps it on the session, so that the web admin knows which game each player runs: game in GET /v1/admin/accounts and /v1/admin/accounts/\<id>. GET /v1/admin/releases (admins only) gives the Releases page its data: main on GitHub, its CI, the hub and the players' games in a chain; the 20 last deployments of the hub (who asked, from and to which commit and protocol, how long each step took, and whether it runs, was replaced, went back by itself or failed), written from the updater's status (hub migration 0025); the CI of main; and which protocol the hub, the servers and the players' games speak. Deploy and Roll back are under /v1/admin/releases too. The updater adds to its status.json the kind of request, the protocols before and after, and when each step started and ended. Not a change of the game's protocol.
