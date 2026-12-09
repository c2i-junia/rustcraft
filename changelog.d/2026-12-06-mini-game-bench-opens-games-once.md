---
kind: feature
area: official-network
---
The mini-game bench opens its games at once: the lobby, or a game through a portal or /play, in a quarter to a third of a second, where it took three and a half. The mods are no longer compiled again at each world opened: their compiled code is kept, in memory and in ~/.cache/rustcraft/wasm, and a mod compiled for the first time takes six times less (on every core, no longer on one). The bench no longer loads the mods of the Abyss pack, of no use on the void world of a game, and has the mods of the other games compiled while one is played. For every server: the sky well of a worldgen mod (the lobby's) is sampled on several threads (106 ms to 34 ms), and the chunks next to a player who joins are made side by side (80 ms to 13 ms in the lobby). Opening a solo world and starting a server compile their mods only once too.
