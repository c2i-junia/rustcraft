---
kind: fix
area: official-network
---
Entering the lobby of the official network, by Join or /lobby, no longer waits for its terrain to be made. A lobby or a game of the network (an ephemeral world) now makes the chunks around its spawn, within the render distance its players get, as it starts, and keeps them loaded with no player near: a lobby left empty forgot its chunks, and the next player waited for them to be made again, about 200 a second on the official server, while their join made those next to them on the tick (0.1 to 0.3 s). Not a change of the game's protocol.
