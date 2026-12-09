---
kind: fix
area: abyss
---
The Abyss's worldgen is no longer disabled after a while in a world ("forcing trap when growing memory"): a pack's worldgen may now take 64 MiB per instance, as its gameplay (it was 32 MiB, which the Abyss outgrew), and the load of a mod (init, load-state, save-state, the load of a worldgen) is told to the operators past 2000 ms instead of 1000 ms, which the Abyss's worldgen load passed on a busy machine.
