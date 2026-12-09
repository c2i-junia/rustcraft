---
kind: fix
area: mobs
---
The world shows as soon as its terrain, its water and its sky can be drawn: the loading card no longer waits for what draws the other players, the mobs, the items and the labels (their shaders' pipelines, made the first time one shows), which come a fraction of a second later. Joining the lobby took 0.3 to 1.2 s more under the card for them; on a server of this computer, the lobby now shows 0.6 s after Join instead of 0.9 s.
