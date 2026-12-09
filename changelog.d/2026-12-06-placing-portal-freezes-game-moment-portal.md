---
kind: fix
area: graphics
---
Placing a portal no longer freezes the game for a moment. Each portal camera's image was made with its pixels on the CPU (about 30 MB at 2560x1440, two per portal), which the game then copied to the renderer and uploaded: 20 to 80 ms on the main thread and 50 to 135 ms more in the copy at each portal placed, then up to 190 ms of the render thread. They are now GPU textures only. And the first pair of portals opened in a game no longer holds the render thread for 0.3 to 3 s: the pipeline that copies a portal camera's frame into its image is built in the background as the game starts.
