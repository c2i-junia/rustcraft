---
kind: fix
area: official-network
---
Coming back to a mini-game with `/play` after leaving it no longer leaves you stuck in its waiting room with no panel and no countdown: a game now knows at once that a player left with `/lobby`, `/play` or the pause menu. Such a player also goes away at once from the other players' world and minimap, where it stayed standing.
