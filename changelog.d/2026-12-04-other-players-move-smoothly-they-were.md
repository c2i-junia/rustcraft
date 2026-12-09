---
kind: feature
area: server
protocol: true
---
The other players move smoothly: they were drawn where each update of the server put them, 20 times a second, and jumped from one to the next, worse with jitter. Each client now draws them a tenth of a second in the past, sliding and turning between the states of the server around that moment, at any frame rate; their walk, head, label, held items, armour and lights follow. A teleport, a respawn or a portal still puts them there at once, a late update is dropped, and when updates stop they go on for a tick then wait. Your own player is unchanged. Protocol 116.
