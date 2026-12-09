---
kind: feature
area: official-network
protocol: true
---
The rules of a mini-game of the official network are chosen in its waiting room. Under the players, each option shows its value; a click on it (or /option \<name>) gives it the next one for everyone, the chat says who changed what, and the votes Ready are taken back. Every game has Match: a single game, the best of 3 or the best of 5. In a best of, the next game begins by itself after short results (no Play again between them), a line under the bar at the top tells the series (Best of 3 · game 2, Ann 1 - 0 Bob) and the last results say who took it (Best of 3 · Ann takes the series); a player who leaves ends it, the other taking it. Each game still gives its shards and experience. Collapse adds Hazards (one of each, or the red floor, the walls or the embers in every round), The Cage adds Length (the usual game, or a short one of 2 rounds won). The options lock once the intro begins, and a Game Night keeps the usual rules. Mods get client.set-waiting-room-options and client.set-round-series, the kit Game::options and Ctx::option. English and French. Protocol 117.
