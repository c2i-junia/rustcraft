---
kind: fix
area: official-network
---
Joining the lobby of the official network again after it restarted no longer sends all its terrain again: the key the game files the chunks of a server under no longer counts the seed of a world made again at each start (the lobby and the games of the network, ephemeral worlds), so the chunks kept on disk are used again and only those that changed are sent. Not a change of the game's protocol.
