---
kind: feature
area: official-network
---
The official server updates without closing when the update changes only the game's server (its worlds, packs and mini-games): the hub keeps running, every world goes on to its end, and the next ones start on the new version. The automatic updates no longer wait for an empty server for such an update. An update of the hub itself closes the server a few seconds rather than about 20: the hub stops at once and comes back with the requests that came meanwhile held for it, the database is saved first only when the update changes it, and a player who joins the official server or starts a world meanwhile waits a moment instead of seeing an error. The web admin shows the version the machine runs as that of its last update.
