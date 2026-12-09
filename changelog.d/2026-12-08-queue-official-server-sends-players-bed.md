---
kind: fix
area: bedwars
---
The queue of the official server no longer sends players to a Bed Wars game already full at one player per team (4 players): they, or their group, go to another game or a new one, instead of being sent back to the lobby ("This game is full"). Mods: network.set-phase-max tells the hub the most players a round takes now, which the kit of the mini-games sends with each phase.
