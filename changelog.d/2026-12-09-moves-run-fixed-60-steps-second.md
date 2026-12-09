---
kind: perf
area: network
protocol: true
---
Moves run at a fixed 60 steps a second, whatever the frame rate (netcode v2): the same keys give the same moves at 30 or 240 fps, the player is drawn smoothly between two steps, and a click or a jump between two steps is never lost. The server moves the players, lands their blows and flies the arrows and the pearls 60 times a second (the world, the mobs and the chunks stay at 20), and takes one move of each player a tick from a short queue that rides out the jitter of the connection: a client sending its moves too fast no longer moves faster, and a blow is judged where it was seen, the time it waited in the queue included. Protocol 143.
