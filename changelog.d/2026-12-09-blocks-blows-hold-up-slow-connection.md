---
kind: feature
area: network
---
Blocks and blows hold up on a slow connection (netcode v2). A block you break or place never flickers back nor comes back from the dead: a refused edit is undone within a round trip, and you fall at once from a block the server refused. The cracks of a block being mined no longer step back while you hit it, and mining sends a crack, not the whole block, to the other players. Placing a stack faster than a round trip no longer shows its count come back, and the pace of your placements follows the server's. A blow is judged where you saw its target, between two steps, creatures included; an arrow, a thrown dagger or a Bed Wars fireball starts as far ahead as your connection is late (at most 120 ms), and hits what you saw on its way. In Bed Wars a block can no longer be placed at a spawn, a shop or a generator only to vanish: the game refuses it at once. Mods: players.set-build-zones takes up to 128 boxes (was 32).
