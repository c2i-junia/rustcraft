---
kind: feature
area: network
protocol: true
---
Smoother play on a connection that loses packets (netcode v2). Your moves go to the server on an unreliable channel, each packet carrying again the last ones not yet acknowledged: a lost packet is made up by the next one instead of holding every later move back until it is sent again. The other players come in snapshots that a lost one never delays, every tick within 48 blocks, every other tick within 96, one tick in four up to your render distance and not beyond; your inventory, your health, air, food and effects, and what the others see of you (held item, armour, accessories) come only when they change. A block placed or broken no longer waits behind the chunks being sent, and a chunk that arrives late no longer undoes it. The server slows the chunks it sends when the connection loses packets or its ping climbs, and speeds them up again once it is clean. Protocol 143: servers and clients must be updated together.
