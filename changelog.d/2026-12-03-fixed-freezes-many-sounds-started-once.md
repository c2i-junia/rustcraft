---
kind: fix
area: audio
---
Fixed freezes when many sounds started at once (hundreds of blocks changed in one tick froze the game for seconds, long enough to lose the connection): a sound played once is decoded once, off the main thread, and at most 8 start in a frame, the nearest first.
