---
kind: fix
area: graphics
---
Entering a world no longer shows the terrain black for a second or so (with the shaders at Ultra), nor half drawn: the loading card now stays until the renderer has also made what the world is drawn with (its shaders' pipelines, made the first time a world is entered), not only the meshes. These are made under the card, with the fog and the water of the game: the fog was added only once in the game, which made the terrain's again, and the water's was started only once water came in sight. In the lobby at Ultra the world shows 1.5 s after the chunks are meshed, the time its shaders take to make, where it showed black at once and drawn 2.5 s later. The wait never passes 3 seconds.
