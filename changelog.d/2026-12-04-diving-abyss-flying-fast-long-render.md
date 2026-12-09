---
kind: feature
area: abyss
---
Diving into the Abyss or flying fast at a long render distance stutters less: the game looks at which chunks can be meshed and copies what each mesh reads on every core instead of the main thread alone, decodes every chunk message off the main thread, unloads at most 2048 chunks a frame (the rest the frames after), and builds the clouds' mesh in the background. In a dive into the Abyss at render distance 32, the frames over 33 ms go from 18 to none, the longest from 50 to 33 ms and the 99th percentile from 28 to 23 ms; a still view is unchanged.
